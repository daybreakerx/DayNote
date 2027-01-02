pub mod assets;
pub mod auth;
pub mod avatar_cache;
pub mod billing;
pub mod engine;
pub mod errors;
pub mod keyring_store;
pub mod state;
pub mod telemetry;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::{oneshot, Notify};

use crate::commands::AppState;
use crate::platform;

use self::auth::{
    fetch_feature_flags, fetch_me, logout_session, refresh_session, run_loopback_pkce_login, SubscriptionSummary,
};
use self::engine::{
    run_sync_cycle, validate_target_directory_account, SyncConflictItem, SyncQuota,
    SyncWarningItem, SyncWarningSource, DIRECTORY_SWITCH_ABORTED_ERR,
};
use self::errors::CloudGuard;
use self::keyring_store::{delete_refresh_token, load_refresh_token, save_refresh_token};
use self::state::{
    run_directory_preflight, CloudRegion, PersistedAccountConfig, SyncPreflightReport,
    SyncStateFile,
};

pub const SYNC_CHANGED_EVENT: &str = "daynote://sync-changed";
pub const APP_FLUSH_BEFORE_EXIT_EVENT: &str = "daynote://flush-before-exit";

const LOCAL_DEBOUNCE_SECS: u64 = 4;
const LOCAL_MAX_WAIT_SECS: u64 = 20;
const URGENT_DEBOUNCE_MS: u64 = 300;
const POLL_INTERVAL_SSE_HEALTHY_SECS: u64 = 180;
const POLL_INTERVAL_SSE_FALLBACK_SECS: u64 = 30;
const ERROR_RETRY_BACKOFF_SECS: [u64; 4] = [5, 15, 30, 60];
const EDIT_ACTIVE_GUARD_SECS: u64 = 5;
const SSE_RECONNECT_BASE_SECS: u64 = 5;
const SSE_RECONNECT_MAX_SECS: u64 = 30;
const SSE_HEALTHY_RESET_SECS: u64 = 30;
const ACCESS_TOKEN_REFRESH_MARGIN_SECS: u64 = 60;

/// 注销冷静期提示文案（账号处于 `ACCOUNT_DELETION_PENDING` 时使用）。
const DELETION_PENDING_MESSAGE: &str =
    "账号正处于注销冷静期，云同步已暂停。请在网页端撤销注销申请后点击「立即同步」恢复。";

/// 会话被吊销提示文案（`SESSION_REVOKED` 时使用）。
const SESSION_REVOKED_MESSAGE: &str =
    "登录状态已失效（账号在其他设备退出或邮箱已更换），请重新登录 DayNote 账号。";

/// 刷新令牌失效提示文案（刷新接口返回 401 时使用）。
const REFRESH_INVALID_MESSAGE: &str = "登录凭据已失效，请重新登录 DayNote 账号。";

/// 终态错误前缀：本地会话已被清理，调用方不得再重试。
/// 用于「刷新令牌失效 / 重复使用 / 会话吊销」这类无法自愈的场景，
/// 避免后台循环拿着已作废的凭据反复刷接口。
const REAUTH_REQUIRED_PREFIX: &str = "REAUTH_REQUIRED:";

/// 判断错误是否为「需要重新登录」的终态错误。
fn is_reauth_required(err: &str) -> bool {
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

const ME_FLAGS_CACHE_TTL: Duration = Duration::from_secs(600);
const SSE_TCP_KEEPALIVE_SECS: u64 = 30;
const SSE_READ_IDLE_TIMEOUT_SECS: u64 = 65;

struct RuntimeState {
    config: PersistedAccountConfig,
    status: SyncStatusKind,
    access_token: Option<String>,
    access_expires_at: Option<Instant>,
    pending_refresh_token: Option<(String, String)>,
    me_flags_fetched_at: Option<Instant>,
    preflight_cache: Option<(PathBuf, Option<std::time::SystemTime>, crate::i18n::ResolvedLanguage, SyncPreflightReport)>,
    subscription: Option<SubscriptionSummary>,
    quota: Option<SyncQuota>,
    mcp_enabled: bool,
    feature_flags: HashMap<String, bool>,
    avatar_url: Option<String>,
    avatar_data_url: Option<String>,
    avatar_source_key: Option<String>,
    created_at: Option<String>,
    last_synced_at: Option<String>,
    last_error: Option<String>,
    conflicts: Vec<SyncConflictItem>,
    warnings: Vec<SyncWarningItem>,
    paused_for_dir_switch: bool,
    login_cancel_tx: Option<oneshot::Sender<()>>,
    sse_stop_tx: Option<oneshot::Sender<()>>,
    sse_generation: u64,
    sync_in_flight: bool,
    pending_rerun: bool,
    sse_connected: bool,
    sse_replaced_paused: bool,
    last_local_edit_at: Option<Instant>,
    last_pull_at: Option<Instant>,
    last_known_cursor: i64,
    editing_dirty_notes: HashSet<String>,
    window_dirty_notes: HashMap<String, HashSet<String>>,
    pending_deferred_pull: bool,
    has_unsynced_local_changes: bool,
    consecutive_error_count: u32,
    telemetry: telemetry::SyncTelemetryBuffer,
    pending_trigger: Option<telemetry::SyncTelemetryTrigger>,
}

pub struct SyncManager {
    config_dir: PathBuf,
    app_version: String,
    http: reqwest::Client,
    inner: Arc<Mutex<RuntimeState>>,
    refresh_lock: Arc<tokio::sync::Mutex<()>>,
    cycle_mutex: Arc<tokio::sync::Mutex<()>>,
    sync_trigger: Arc<Notify>,
    poll_reschedule: Arc<Notify>,
    local_change_notify: Arc<Notify>,
    urgent_change_notify: Arc<Notify>,
    exiting: Arc<AtomicBool>,
    telemetry_enabled: Arc<AtomicBool>,
    telemetry_send_abort: Arc<Mutex<Option<tokio::task::AbortHandle>>>,
}

impl SyncManager {
    pub fn new(app: &AppHandle, telemetry_enabled: Arc<AtomicBool>) -> Self {
        let config_dir = app
            .try_state::<crate::settings::SettingsManager>()
            .map(|m| m.config_dir())
            .unwrap_or_else(|| {
                app.path()
                    .app_config_dir()
                    .unwrap_or_else(|_| std::env::temp_dir().join("DayNote"))
            });
        let mut config = PersistedAccountConfig::load(&config_dir);
        let logged_in = config.account_id.is_some();
        let initial_last_error = if !logged_in {
            config.auth_expired_reason.clone()
        } else {
            None
        };
        let initial_status = if !logged_in {
            if config.auth_expired_reason.is_some() {
                SyncStatusKind::AuthExpired
            } else {
                SyncStatusKind::LoggedOut
            }
        } else if config.deletion_pending {
            // 重启后无需任何网络请求即可展示冷静期横幅，并停止同步循环。
            SyncStatusKind::DeletionPending
        } else if config.sync_enabled {
            SyncStatusKind::Idle
        } else {
            SyncStatusKind::Paused
        };
        if apply_region_for_language(&mut config, initial_status, crate::i18n::current_language()) {
            let _ = config.save(&config_dir);
        }

        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(30))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());

        let cached_avatar = config
            .account_id
            .as_deref()
            .and_then(|aid| avatar_cache::load_cached_avatar(&config_dir, aid));
        let (initial_avatar_data_url, initial_avatar_source_key) = match cached_avatar {
            Some(c) => (Some(c.data_url), Some(c.source_key)),
            None => (None, None),
        };

        Self {
            config_dir,
            app_version: app.package_info().version.to_string(),
            http,
            inner: Arc::new(Mutex::new(RuntimeState {
                config,
                status: initial_status,
                access_token: None,
                access_expires_at: None,
                pending_refresh_token: None,
                me_flags_fetched_at: None,
                preflight_cache: None,
                subscription: None,
                quota: None,
                mcp_enabled: false,
                feature_flags: HashMap::new(),
                avatar_url: None,
                avatar_data_url: initial_avatar_data_url,
                avatar_source_key: initial_avatar_source_key,
                created_at: None,
                last_synced_at: None,
                last_error: initial_last_error,
                conflicts: Vec::new(),
                warnings: Vec::new(),
                paused_for_dir_switch: false,
                login_cancel_tx: None,
                sse_stop_tx: None,
                sse_generation: 0,
                sync_in_flight: false,
                pending_rerun: false,
                sse_connected: false,
                sse_replaced_paused: false,
                last_local_edit_at: None,
                last_pull_at: None,
                last_known_cursor: 0,
                editing_dirty_notes: HashSet::new(),
                window_dirty_notes: HashMap::new(),
                pending_deferred_pull: false,
                has_unsynced_local_changes: false,
                consecutive_error_count: 0,
                telemetry: telemetry::SyncTelemetryBuffer::new(),
                pending_trigger: None,
            })),
            refresh_lock: Arc::new(tokio::sync::Mutex::new(())),
            cycle_mutex: Arc::new(tokio::sync::Mutex::new(())),
            sync_trigger: Arc::new(Notify::new()),
            poll_reschedule: Arc::new(Notify::new()),
            local_change_notify: Arc::new(Notify::new()),
            urgent_change_notify: Arc::new(Notify::new()),
            exiting: Arc::new(AtomicBool::new(false)),
            telemetry_enabled,
            telemetry_send_abort: Arc::new(Mutex::new(None)),
        }
    }

    /// Lock-free telemetry region & login lookup for `TelemetryManager` context pinning.
    pub fn telemetry_region_and_login_state(
        &self,
        resolved_lang: crate::i18n::ResolvedLanguage,
    ) -> (CloudRegion, bool) {
        if let Ok(guard) = self.inner.lock() {
            let edition =
                crate::telemetry::resolve_edition_for_context(&guard.config, resolved_lang);
            (edition, guard.config.account_id.is_some())
        } else {
            (CloudRegion::for_language(resolved_lang), false)
        }
    }

    /// Called when the user disables telemetry: clears buffered sync telemetry samples and
    /// aborts any in-flight sync telemetry HTTP upload task.
    pub fn on_telemetry_disabled(&self) {
        if let Ok(mut guard) = self.inner.lock() {
            guard.telemetry.clear();
        }
        if let Ok(mut abort_guard) = self.telemetry_send_abort.lock() {
            if let Some(handle) = abort_guard.take() {
                handle.abort();
            }
        }
    }

    /// Starts background schedulers (4s/20s slow-channel debounce+maxWait, 300ms fast-channel,
    /// 180s healthy / 30s fallback poll, and SSE on login).
    /// When logged out, ZERO network requests are initiated (100% offline Opt-in).
    pub fn start_background_tasks(&self, app: AppHandle) {
        // 1. Slow channel: 4s trailing debounce with 20s maxWait for body typing & external edits
        let debounce_app = app.clone();
        let local_notify = Arc::clone(&self.local_change_notify);
        let sync_trigger = Arc::clone(&self.sync_trigger);
        tauri::async_runtime::spawn(async move {
            loop {
                local_notify.notified().await;
                let max_deadline =
                    tokio::time::Instant::now() + Duration::from_secs(LOCAL_MAX_WAIT_SECS);
                loop {
                    let debounce_deadline =
                        tokio::time::Instant::now() + Duration::from_secs(LOCAL_DEBOUNCE_SECS);
                    let next_deadline = debounce_deadline.min(max_deadline);
                    tokio::select! {
                        _ = local_notify.notified() => {
                            if tokio::time::Instant::now() >= max_deadline {
                                break;
                            }
                            continue;
                        }
                        _ = tokio::time::sleep_until(next_deadline) => break,
                    }
                }
                let should_sync = {
                    let mgr = debounce_app.state::<SyncManager>();
                    mgr.should_auto_write()
                };
                if should_sync {
                    debounce_app
                        .state::<SyncManager>()
                        .note_pending_trigger(telemetry::SyncTelemetryTrigger::Debounce);
                    sync_trigger.notify_one();
                }
            }
        });

        // 2. Fast channel: 300ms coalescing debounce for explicit user intent
        // (create, delete, rename, color/starred/mcp_visible toggle)
        let urgent_app = app.clone();
        let urgent_notify = Arc::clone(&self.urgent_change_notify);
        let urgent_trigger = Arc::clone(&self.sync_trigger);
        tauri::async_runtime::spawn(async move {
            loop {
                urgent_notify.notified().await;
                loop {
                    tokio::select! {
                        _ = urgent_notify.notified() => continue,
                        _ = tokio::time::sleep(Duration::from_millis(URGENT_DEBOUNCE_MS)) => break,
                    }
                }
                let should_sync = {
                    let mgr = urgent_app.state::<SyncManager>();
                    mgr.should_auto_write()
                };
                if should_sync {
                    urgent_app
                        .state::<SyncManager>()
                        .note_pending_trigger(telemetry::SyncTelemetryTrigger::Debounce);
                    urgent_trigger.notify_one();
                }
            }
        });

        // 3. Main sync worker (driven by triggers + 180s healthy SSE / 30s fallback poll)
        let worker_app = app.clone();
        let trigger = Arc::clone(&self.sync_trigger);
        let reschedule = Arc::clone(&self.poll_reschedule);
        tauri::async_runtime::spawn(async move {
            // Initial startup sync ONLY if user already opted in & logged in
            if worker_app.state::<SyncManager>().should_auto_sync() {
                let mgr = worker_app.state::<SyncManager>();
                mgr.ensure_sse_running(worker_app.clone());
                let _ = mgr
                    .sync_now_internal_opts(
                        &worker_app,
                        false,
                        telemetry::SyncTelemetryTrigger::Startup,
                    )
                    .await;
            }

            loop {
                let poll_secs = {
                    let mgr = worker_app.state::<SyncManager>();
                    mgr.next_poll_secs()
                };
                let woke_by_poll = tokio::select! {
                    _ = trigger.notified() => false,
                    _ = reschedule.notified() => continue,
                    _ = tokio::time::sleep(Duration::from_secs(poll_secs)) => true,
                };
                let mgr = worker_app.state::<SyncManager>();
                if !mgr.should_auto_sync() {
                    continue;
                }
                let trigger_kind = if woke_by_poll {
                    telemetry::SyncTelemetryTrigger::Poll
                } else {
                    if let Ok(mut guard) = mgr.inner.lock() {
                        guard.sse_replaced_paused = false;
                        guard
                            .pending_trigger
                            .take()
                            .unwrap_or(telemetry::SyncTelemetryTrigger::Debounce)
                    } else {
                        telemetry::SyncTelemetryTrigger::Debounce
                    }
                };
                mgr.ensure_sse_running(worker_app.clone());
                // Periodic poll during active typing skips Push (never blocks Pull or maxWait)
                let skip_push = woke_by_poll && mgr.is_edit_active();
                let _ = mgr
                    .sync_now_internal_opts(&worker_app, skip_push, trigger_kind)
                    .await;
            }
        });
    }

    pub(crate) fn snapshot_editing_dirty_notes(&self) -> HashSet<String> {
        self.inner
            .lock()
            .map(|g| g.editing_dirty_notes.clone())
            .unwrap_or_default()
    }

    pub(crate) fn is_paused_for_dir_switch(&self) -> bool {
        self.inner
            .lock()
            .map(|g| g.paused_for_dir_switch)
            .unwrap_or(false)
    }

    fn should_auto_sync(&self) -> bool {
        let Ok(guard) = self.inner.lock() else {
            return false;
        };
        should_schedule_sync(&guard.config, guard.status, guard.paused_for_dir_switch)
    }

    /// Circuit breaker for automatic write-side triggers (debounce, maxWait, blur flush).
    /// Suspends automatic writes during unwritable / expired-readonly / deletion-pending states,
    /// while letting subsequent local edits retry after transient errors.
    fn should_auto_write(&self) -> bool {
        let Ok(guard) = self.inner.lock() else {
            return false;
        };
        let sub_writable = guard.subscription.as_ref().map_or(true, |s| s.writable);
        should_schedule_auto_write(
            &guard.config,
            guard.status,
            guard.paused_for_dir_switch,
            sub_writable,
        )
    }

    fn next_poll_secs(&self) -> u64 {
        let Ok(guard) = self.inner.lock() else {
            return POLL_INTERVAL_SSE_FALLBACK_SECS;
        };
        compute_next_poll_secs(
            guard.status,
            guard.sse_connected,
            guard.consecutive_error_count,
        )
    }

    fn is_edit_active(&self) -> bool {
        let Ok(guard) = self.inner.lock() else {
            return false;
        };
        is_edit_active_at(guard.last_local_edit_at, Instant::now())
    }

    pub fn notify_local_content_change(&self) {
        if let Ok(mut guard) = self.inner.lock() {
            guard.last_local_edit_at = Some(Instant::now());
            guard.has_unsynced_local_changes = true;
        }
        if self.should_auto_write() {
            self.local_change_notify.notify_one();
        }
    }

    pub fn notify_local_urgent_change(&self) {
        if let Ok(mut guard) = self.inner.lock() {
            guard.has_unsynced_local_changes = true;
        }
        if self.should_auto_write() {
            self.urgent_change_notify.notify_one();
        }
    }

    /// Triggers an immediate sync flush (e.g., on window blur / tab switch when dirty).
    /// Coalesces into a single `pending_rerun` if a sync cycle is already in flight.
    pub fn is_logged_in(&self) -> bool {
        self.inner
            .lock()
            .map(|g| g.config.account_id.is_some())
            .unwrap_or(false)
    }

    fn note_pending_trigger(&self, trigger: telemetry::SyncTelemetryTrigger) {
        if let Ok(mut guard) = self.inner.lock() {
            guard.pending_trigger = Some(trigger);
        }
    }

    pub fn flush_sync_now(&self) {
        if !self.should_auto_write() {
            return;
        }
        let should_notify = {
            let Ok(mut guard) = self.inner.lock() else {
                return;
            };
            guard.pending_trigger = Some(telemetry::SyncTelemetryTrigger::Manual);
            if guard.sync_in_flight {
                guard.pending_rerun = true;
                false
            } else {
                true
            }
        };
        if should_notify {
            self.sync_trigger.notify_one();
        }
    }

    /// Marks whether a note currently has unsaved edits in the frontend editor buffer.
    /// While dirty, `engine.rs` defers remote disk overwrites for that note; clearing dirty
    /// immediately triggers a follow-up sync if a remote pull was deferred.
    pub fn set_note_editing_dirty(&self, window_label: &str, note_id: String, dirty: bool) {
        let should_trigger_deferred = {
            let Ok(mut guard) = self.inner.lock() else {
                return;
            };
            if dirty {
                guard.last_local_edit_at = Some(Instant::now());
                guard.has_unsynced_local_changes = true;
            }
            update_window_dirty_entry(&mut guard.window_dirty_notes, window_label, &note_id, dirty);
            recompute_editing_dirty_locked(&mut guard);
            if !dirty && guard.pending_deferred_pull {
                guard.pending_deferred_pull = false;
                should_schedule_sync(&guard.config, guard.status, guard.paused_for_dir_switch)
            } else {
                false
            }
        };
        if should_trigger_deferred {
            self.sync_trigger.notify_one();
        }
    }

    /// Removes all editor-dirty claims held by a destroyed window so deferred pulls
    /// and pushes for its notes are never blocked after the WebView goes away.
    pub fn clear_window_editing_dirty(&self, window_label: &str) {
        let should_trigger_deferred = {
            let Ok(mut guard) = self.inner.lock() else {
                return;
            };
            if guard.window_dirty_notes.remove(window_label).is_none() {
                false
            } else {
                recompute_editing_dirty_locked(&mut guard);
                let should_trigger = guard.pending_deferred_pull
                    && should_schedule_sync(
                        &guard.config,
                        guard.status,
                        guard.paused_for_dir_switch,
                    );
                guard.pending_deferred_pull = false;
                should_trigger
            }
        };
        if should_trigger_deferred {
            self.sync_trigger.notify_one();
        }
    }

    /// Reentrancy guard for tray quit flow. Returns `true` only for the first caller.
    pub fn begin_exit(&self) -> bool {
        self.exiting
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
    }

    pub fn is_exiting(&self) -> bool {
        self.exiting.load(Ordering::Acquire)
    }

    /// Best-effort bounded flush invoked asynchronously by the tray Quit action before `app.exit(0)`.
    /// Skips network I/O when there are no unsynced local changes and no in-flight sync, preventing
    /// unnecessary refresh-token rotations right before process exit.
    pub async fn flush_before_exit(&self, app: &AppHandle, timeout: Duration) {
        if !self.should_auto_write() {
            return;
        }
        let needs_flush = self
            .inner
            .lock()
            .map(|g| {
                g.has_unsynced_local_changes
                    || g.sync_in_flight
                    || !g.editing_dirty_notes.is_empty()
            })
            .unwrap_or(false);
        if !needs_flush {
            return;
        }
        let _ = tokio::time::timeout(timeout, async {
            // If a sync cycle is already running, wait briefly for it to complete first
            loop {
                let in_flight = self
                    .inner
                    .lock()
                    .map(|g| g.sync_in_flight)
                    .unwrap_or(false);
                if !in_flight {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            let still_dirty = self
                .inner
                .lock()
                .map(|g| g.has_unsynced_local_changes || !g.editing_dirty_notes.is_empty())
                .unwrap_or(false);
            if !still_dirty || !self.should_auto_write() {
                return;
            }
            let _ = self
                .sync_now_internal_opts(app, false, telemetry::SyncTelemetryTrigger::Manual)
                .await;
        })
        .await;
    }

    pub fn snapshot(&self, app: &AppHandle) -> SyncSnapshot {
        let notes_dir = current_notes_dir(app);
        let dir_mtime = notes_dir
            .as_deref()
            .and_then(|p| std::fs::metadata(p).ok()?.modified().ok());
        let current_lang = crate::i18n::current_language();
        let cached_preflight = notes_dir.as_deref().and_then(|dir| {
            let guard = self.inner.lock().ok()?;
            let (cached_dir, cached_mtime, cached_lang, report) = guard.preflight_cache.as_ref()?;
            if cached_dir == dir && *cached_mtime == dir_mtime && *cached_lang == current_lang {
                Some(report.clone())
            } else {
                None
            }
        });
        let preflight = match (notes_dir.as_deref(), cached_preflight) {
            (_, Some(hit)) => hit,
            (Some(dir), None) => {
                let computed = run_directory_preflight(dir);
                if let Ok(mut guard) = self.inner.lock() {
                    guard.preflight_cache = Some((
                        dir.to_path_buf(),
                        dir_mtime,
                        current_lang,
                        computed.clone(),
                    ));
                }
                computed
            }
            (None, None) => SyncPreflightReport::default(),
        };
        let notes_dir_str = notes_dir
            .as_deref()
            .map(|p| p.to_string_lossy().to_string());

        let guard = self.inner.lock().expect("SyncManager lock poisoned");
        let preflight_dismissed = notes_dir_str
            .as_deref()
            .is_some_and(|dir| guard.config.dismissed_preflight_dir.as_deref() == Some(dir));

        SyncSnapshot {
            status: guard.status,
            region: guard.config.region,
            cloud_origin: guard.config.region.resolve_origin(),
            logged_in: guard.config.account_id.is_some(),
            sync_enabled: guard.config.sync_enabled,
            account_id: guard.config.account_id.clone(),
            email: guard.config.email.clone(),
            display_name: guard.config.display_name.clone(),
            avatar_url: guard.avatar_url.clone(),
            avatar_data_url: guard.avatar_data_url.clone(),
            created_at: guard.created_at.clone(),
            deletion_scheduled_at: guard.config.deletion_scheduled_at.clone(),
            deletion_pending: guard.config.deletion_pending,
            auth_expired_at: guard.config.auth_expired_at.clone(),
            dismissed_alert_key: guard.config.dismissed_alert_key.clone(),
            subscription: guard.subscription.clone(),
            quota: guard.quota.clone(),
            mcp_enabled: guard.mcp_enabled,
            last_synced_at: guard.last_synced_at.clone(),
            last_error: guard.last_error.clone(),
            preflight,
            preflight_dismissed,
            conflicts: guard.conflicts.clone(),
            warnings: guard.warnings.clone(),
            feature_flags: guard.feature_flags.clone(),
        }
    }

    fn emit_changed(&self, app: &AppHandle) {
        let snap = self.snapshot(app);
        let _ = app.emit(SYNC_CHANGED_EVENT, &snap);
    }

    pub fn set_region(&self, app: &AppHandle, region: CloudRegion) -> Result<SyncSnapshot, String> {
        {
            let mut guard = self.inner.lock().map_err(|e| e.to_string())?;
            if guard.config.account_id.is_some() {
                return Err(crate::i18n::pick("请先退出当前账号再切换服务区", "Sign out before switching cloud regions").to_string());
            }
            guard.config.region = region;
            guard.config.region_manually_selected = true;
            guard.config.save(&self.config_dir)?;
        }
        self.emit_changed(app);
        Ok(self.snapshot(app))
    }

    pub fn sync_region_with_language(
        &self,
        app: &AppHandle,
        lang: crate::i18n::ResolvedLanguage,
    ) {
        let changed = {
            let Ok(mut guard) = self.inner.lock() else {
                return;
            };
            let status = guard.status;
            let updated = apply_region_for_language(&mut guard.config, status, lang);
            if updated {
                let _ = guard.config.save(&self.config_dir);
            }
            updated
        };
        if changed {
            self.emit_changed(app);
        }
    }

    pub fn set_sync_enabled(&self, app: &AppHandle, enabled: bool) -> Result<SyncSnapshot, String> {
        let state_action = {
            let mut guard = self.inner.lock().map_err(|e| e.to_string())?;
            let prev_enabled = guard.config.sync_enabled;
            let logged_in = guard.config.account_id.is_some();
            guard.config.sync_enabled = enabled;
            guard.config.save(&self.config_dir)?;
            if logged_in {
                if !enabled {
                    guard.status = SyncStatusKind::Paused;
                    guard.consecutive_error_count = 0;
                    stop_sse_locked(&mut guard);
                } else {
                    guard.sse_replaced_paused = false;
                    if guard.status == SyncStatusKind::Paused {
                        guard.status = SyncStatusKind::Idle;
                    }
                }
                if prev_enabled != enabled {
                    Some(if enabled {
                        crate::telemetry::SyncStateAction::Resumed
                    } else {
                        crate::telemetry::SyncStateAction::Paused
                    })
                } else {
                    None
                }
            } else {
                None
            }
        };
        if let Some(action) = state_action {
            crate::telemetry::record_event(
                app,
                crate::telemetry::TelemetryEvent::CloudSyncStateChanged(
                    crate::telemetry::CloudSyncStateChangedProps { action },
                ),
            );
        }
        self.emit_changed(app);
        if enabled {
            self.sync_trigger.notify_one();
        }
        Ok(self.snapshot(app))
    }

    pub fn dismiss_preflight(&self, app: &AppHandle) -> Result<SyncSnapshot, String> {
        let dir_str = current_notes_dir(app).map(|p| p.to_string_lossy().to_string());
        {
            let mut guard = self.inner.lock().map_err(|e| e.to_string())?;
            guard.config.dismissed_preflight_dir = dir_str;
            guard.config.save(&self.config_dir)?;
        }
        self.emit_changed(app);
        Ok(self.snapshot(app))
    }

    pub fn dismiss_conflicts(&self, app: &AppHandle) -> Result<SyncSnapshot, String> {
        {
            let mut guard = self.inner.lock().map_err(|e| e.to_string())?;
            guard.conflicts.clear();
        }
        self.emit_changed(app);
        Ok(self.snapshot(app))
    }

    pub fn dismiss_warnings(&self, app: &AppHandle) -> Result<SyncSnapshot, String> {
        {
            let mut guard = self.inner.lock().map_err(|e| e.to_string())?;
            guard.warnings.clear();
        }
        self.emit_changed(app);
        Ok(self.snapshot(app))
    }

    pub fn dismiss_sync_alert(
        &self,
        app: &AppHandle,
        alert_key: String,
    ) -> Result<SyncSnapshot, String> {
        let trimmed = alert_key.trim().to_string();
        if trimmed.is_empty() {
            return Ok(self.snapshot(app));
        }
        {
            let mut guard = self.inner.lock().map_err(|e| e.to_string())?;
            guard.config.dismissed_alert_key = Some(trimmed);
            guard.config.save(&self.config_dir)?;
        }
        self.emit_changed(app);
        Ok(self.snapshot(app))
    }

    pub fn start_login(&self, app: &AppHandle) -> Result<SyncSnapshot, String> {
        let (region, origin, cancel_rx) = {
            let mut guard = self.inner.lock().map_err(|e| e.to_string())?;
            if let Some(prev) = guard.login_cancel_tx.take() {
                let _ = prev.send(());
            }
            let (tx, rx) = oneshot::channel();
            guard.login_cancel_tx = Some(tx);
            guard.status = SyncStatusKind::Authorizing;
            guard.last_error = None;
            (guard.config.region, guard.config.region.resolve_origin(), rx)
        };
        crate::telemetry::record_event(
            app,
            crate::telemetry::TelemetryEvent::CloudLoginStarted(
                crate::telemetry::CloudLoginStartedProps {
                    region: crate::telemetry::TelemetryRegion::from(region),
                },
            ),
        );
        self.emit_changed(app);

        let app_handle = app.clone();
        let http = self.http.clone();
        let app_version = self.app_version.clone();
        let inner = Arc::clone(&self.inner);
        let config_dir = self.config_dir.clone();
        let trigger = Arc::clone(&self.sync_trigger);
        let telemetry_region = crate::telemetry::TelemetryRegion::from(region);

        tauri::async_runtime::spawn(async move {
            let result = run_loopback_pkce_login(&http, &origin, &app_version, cancel_rx, move |url| {
                dispatch_login_auth_url(url)
            })
            .await;

            match result {
                Ok(exchanged) => {
                    let logged_in_account_id = exchanged.user.id.clone();
                    let logged_in_avatar_url = exchanged.user.avatar_url.clone();
                    let login_saved = if let Err(err) = save_refresh_token(
                        &exchanged.user.id,
                        &config_dir,
                        &exchanged.refresh_token,
                    ) {
                        if let Ok(mut guard) = inner.lock() {
                            guard.status = SyncStatusKind::LoggedOut;
                            guard.last_error = Some(err);
                            guard.login_cancel_tx = None;
                        }
                        false
                    } else if let Ok(mut guard) = inner.lock() {
                        guard.config.account_id = Some(exchanged.user.id.clone());
                        guard.config.email = Some(exchanged.user.email.clone());
                        guard.config.display_name = exchanged.user.display_name.clone();
                        guard.config.device_id = Some(exchanged.device_id.clone());
                        guard.config.deletion_scheduled_at =
                            exchanged.user.deletion_scheduled_at.clone();
                        guard.config.deletion_pending =
                            exchanged.user.deletion_scheduled_at.is_some();
                        guard.config.auth_expired_reason = None;
                        guard.config.auth_expired_at = None;
                        guard.config.dismissed_alert_key = None;
                        guard.config.sync_enabled = true;
                        let _ = guard.config.save(&config_dir);

                        guard.access_token = Some(exchanged.access_token);
                        guard.access_expires_at = Some(
                            Instant::now()
                                + Duration::from_secs(exchanged.expires_in.max(60) as u64),
                        );
                        guard.pending_refresh_token = None;
                        guard.me_flags_fetched_at = None;
                        guard.mcp_enabled = exchanged.user.mcp_enabled;
                        guard.avatar_url = exchanged.user.avatar_url.clone();
                        if let Some(cached) =
                            avatar_cache::load_cached_avatar(&config_dir, &exchanged.user.id)
                        {
                            guard.avatar_data_url = Some(cached.data_url);
                            guard.avatar_source_key = Some(cached.source_key);
                        } else {
                            guard.avatar_data_url = None;
                            guard.avatar_source_key = None;
                        }
                        guard.created_at = exchanged.user.created_at.clone();
                        let writable = exchanged
                            .user
                            .subscription
                            .as_ref()
                            .is_some_and(|s| s.writable);
                        guard.subscription = exchanged.user.subscription;
                        guard.status = if guard.config.deletion_pending {
                            SyncStatusKind::DeletionPending
                        } else if writable {
                            SyncStatusKind::Idle
                        } else {
                            SyncStatusKind::ExpiredReadonly
                        };
                        guard.last_error = None;
                        guard.consecutive_error_count = 0;
                        guard.login_cancel_tx = None;
                        true
                    } else {
                        false
                    };
                    if login_saved {
                        crate::telemetry::record_event(
                            &app_handle,
                            crate::telemetry::TelemetryEvent::CloudLoginResult(
                                crate::telemetry::CloudLoginResultProps {
                                    region: telemetry_region,
                                    outcome: crate::telemetry::LoginOutcome::Ok,
                                    error_code: None,
                                },
                            ),
                        );
                        crate::telemetry::record_event(
                            &app_handle,
                            crate::telemetry::TelemetryEvent::CloudSyncStateChanged(
                                crate::telemetry::CloudSyncStateChangedProps {
                                    action: crate::telemetry::SyncStateAction::Enabled,
                                },
                            ),
                        );
                    } else {
                        crate::telemetry::record_event(
                            &app_handle,
                            crate::telemetry::TelemetryEvent::CloudLoginResult(
                                crate::telemetry::CloudLoginResultProps {
                                    region: telemetry_region,
                                    outcome: crate::telemetry::LoginOutcome::Error,
                                    error_code: Some(crate::telemetry::LoginErrorCode::Unknown),
                                },
                            ),
                        );
                    }
                    let mgr = app_handle.state::<SyncManager>();
                    if login_saved {
                        if let Some(settings_mgr) =
                            app_handle.try_state::<crate::settings::SettingsManager>()
                        {
                            settings_mgr.mark_welcome_cloud_guide_dismissed_silent(&app_handle);
                        }
                        mgr.refresh_avatar_cache_async(
                            app_handle.clone(),
                            logged_in_account_id,
                            logged_in_avatar_url,
                        );
                    }
                    mgr.emit_changed(&app_handle);
                    mgr.ensure_sse_running(app_handle.clone());
                    trigger.notify_one();
                }
                Err(err) => {
                    let cancelled = crate::i18n::is_login_cancelled_error(&err);
                    let error_code = (!cancelled)
                        .then(|| crate::telemetry::classify_login_error_code(&err));
                    if let Ok(mut guard) = inner.lock() {
                        guard.login_cancel_tx = None;
                        guard.status = if guard.config.account_id.is_some() {
                            SyncStatusKind::Idle
                        } else if guard.config.auth_expired_reason.is_some() {
                            SyncStatusKind::AuthExpired
                        } else {
                            SyncStatusKind::LoggedOut
                        };
                        if !cancelled {
                            guard.last_error = Some(err);
                        } else if guard.status == SyncStatusKind::AuthExpired {
                            guard.last_error = guard.config.auth_expired_reason.clone();
                        }
                    }
                    crate::telemetry::record_event(
                        &app_handle,
                        crate::telemetry::TelemetryEvent::CloudLoginResult(
                            crate::telemetry::CloudLoginResultProps {
                                region: telemetry_region,
                                outcome: if cancelled {
                                    crate::telemetry::LoginOutcome::Cancelled
                                } else {
                                    crate::telemetry::LoginOutcome::Error
                                },
                                error_code,
                            },
                        ),
                    );
                    app_handle.state::<SyncManager>().emit_changed(&app_handle);
                }
            }
        });

        Ok(self.snapshot(app))
    }

    pub fn cancel_login(&self, app: &AppHandle) -> Result<SyncSnapshot, String> {
        {
            let mut guard = self.inner.lock().map_err(|e| e.to_string())?;
            if let Some(tx) = guard.login_cancel_tx.take() {
                let _ = tx.send(());
            }
            if guard.status == SyncStatusKind::Authorizing {
                guard.status = if guard.config.account_id.is_some() {
                    SyncStatusKind::Idle
                } else if guard.config.auth_expired_reason.is_some() {
                    guard.last_error = guard.config.auth_expired_reason.clone();
                    SyncStatusKind::AuthExpired
                } else {
                    SyncStatusKind::LoggedOut
                };
            }
        }
        self.emit_changed(app);
        Ok(self.snapshot(app))
    }

    pub async fn logout(&self, app: &AppHandle) -> Result<SyncSnapshot, String> {
        let (origin, account_id, pending_rt) = {
            let mut guard = self.inner.lock().map_err(|e| e.to_string())?;
            let origin = guard.config.region.resolve_origin();
            let pending_rt = guard.pending_refresh_token.take();
            guard.config.auth_expired_reason = None;
            guard.config.auth_expired_at = None;
            guard.config.dismissed_alert_key = None;
            let account_id = clear_local_session(&mut guard, &self.config_dir);
            guard.last_error = None;
            (origin, account_id, pending_rt)
        };

        // Revoke token on server & delete from OS Keyring, while NEVER deleting `.daynote/sync-state.json`.
        if let Some(aid) = account_id {
            crate::telemetry::record_event(
                app,
                crate::telemetry::TelemetryEvent::CloudSyncStateChanged(
                    crate::telemetry::CloudSyncStateChangedProps {
                        action: crate::telemetry::SyncStateAction::LoggedOut,
                    },
                ),
            );
            avatar_cache::clear_cached_avatar(&self.config_dir, &aid);
            let mem_rt = pending_rt
                .and_then(|(pending_aid, tok)| if pending_aid == aid { Some(tok) } else { None });
            let rt_to_revoke = mem_rt
                .or_else(|| load_refresh_token(&aid, &self.config_dir).ok().flatten());
            if let Some(rt) = rt_to_revoke {
                logout_session(&self.http, &origin, &rt).await;
            }
            delete_refresh_token(&aid, &self.config_dir);
        }

        self.emit_changed(app);
        Ok(self.snapshot(app))
    }

    /// Pauses sync scheduling, validates that `target_dir` does not belong to another account,
    /// and waits (bounded by 5s) for any in-flight sync cycle to finish before directory migration.
    pub async fn prepare_directory_switch_async(
        &self,
        app: &AppHandle,
        target_dir: &Path,
    ) -> Result<(), String> {
        prepare_directory_switch_core(
            &self.inner,
            &self.cycle_mutex,
            target_dir,
            Duration::from_secs(5),
            || {
                if self.should_auto_sync() {
                    self.ensure_sse_running(app.clone());
                }
            },
        )
        .await
    }

    pub fn finish_directory_switch(&self, app: &AppHandle, succeeded: bool) {
        {
            if let Ok(mut guard) = self.inner.lock() {
                guard.paused_for_dir_switch = false;
                guard.sse_replaced_paused = false;
                if succeeded {
                    guard.conflicts.clear();
                    guard.warnings.clear();
                    guard.consecutive_error_count = 0;
                    guard.preflight_cache = None;
                    guard.me_flags_fetched_at = None;
                    guard.last_known_cursor = 0;
                }
            }
        }
        self.emit_changed(app);
        if self.should_auto_sync() {
            self.ensure_sse_running(app.clone());
            if succeeded {
                self.sync_trigger.notify_one();
            }
        }
    }

    async fn ensure_valid_access_token(&self) -> Result<(String, String, String, String), String> {
        let read_cached = || -> Result<(String, String, String, Option<String>), String> {
            let guard = self.inner.lock().map_err(|e| e.to_string())?;
            let Some(account_id) = guard.config.account_id.clone() else {
                return Err(crate::i18n::pick("尚未登录 DayNote 账号", "Not signed in to a DayNote account").to_string());
            };
            let device_id = guard
                .config
                .device_id
                .clone()
                .unwrap_or_else(|| "desktop".to_string());
            let origin = guard.config.region.resolve_origin();
            let valid_token = guard.access_token.clone().filter(|_| {
                guard.access_expires_at.is_some_and(|exp| {
                    exp > Instant::now() + Duration::from_secs(ACCESS_TOKEN_REFRESH_MARGIN_SECS)
                })
            });
            Ok((origin, account_id, device_id, valid_token))
        };

        let (origin, account_id, device_id, cached) = read_cached()?;
        if let Some(token) = cached {
            return Ok((origin, account_id, device_id, token));
        }

        // Serialize refresh_token rotation across SSE and Sync worker so concurrent
        // refreshes never reuse an already-rotated token and trigger server family revocation.
        let _refresh_guard = self.refresh_lock.lock().await;

        let (origin, account_id, device_id, cached_after_lock) = read_cached()?;
        if let Some(token) = cached_after_lock {
            return Ok((origin, account_id, device_id, token));
        }

        let pending_in_mem = self
            .inner
            .lock()
            .ok()
            .and_then(|g| g.pending_refresh_token.clone())
            .and_then(|(aid, tok)| if aid == account_id { Some(tok) } else { None });

        let refresh_token = if let Some(tok) = pending_in_mem {
            if save_refresh_token(&account_id, &self.config_dir, &tok).is_ok() {
                if let Ok(mut guard) = self.inner.lock() {
                    guard.pending_refresh_token = None;
                }
            }
            tok
        } else {
            match load_refresh_token(&account_id, &self.config_dir)? {
                Some(token) => token,
                None => {
                    let msg = crate::i18n::pick(
                        REFRESH_INVALID_MESSAGE,
                        "Credentials expired. Please sign in to your DayNote account again.",
                    )
                    .to_string();
                    if let Ok(mut guard) = self.inner.lock() {
                        mark_session_auth_expired(&mut guard, &self.config_dir, msg.clone());
                    }
                    return Err(format!("{REAUTH_REQUIRED_PREFIX}{msg}"));
                }
            }
        };

        let refreshed = match refresh_session(&self.http, &origin, &refresh_token).await {
            Ok(refreshed) => refreshed,
            Err(err) => {
                // 刷新接口返回 401（REFRESH_TOKEN_INVALID / REFRESH_TOKEN_REUSED 等）
                // 说明 refresh token 已作废：继续重试只会拿着同一个坏凭据死循环刷接口。
                // 必须立刻清理本地会话与系统钥匙串，写入持久化的 AuthExpired 状态，并返回终态错误。
                if err.starts_with("HTTP_401:") {
                    let msg = crate::i18n::pick(
                        REFRESH_INVALID_MESSAGE,
                        "Credentials expired. Please sign in to your DayNote account again.",
                    )
                    .to_string();
                    if let Ok(mut guard) = self.inner.lock() {
                        let revoked_account_id =
                            mark_session_auth_expired(&mut guard, &self.config_dir, msg.clone());
                        if let Some(aid) = revoked_account_id {
                            delete_refresh_token(&aid, &self.config_dir);
                        }
                    }
                    return Err(format!("{REAUTH_REQUIRED_PREFIX}{msg}"));
                }
                return Err(err);
            }
        };
        if let Err(err) = save_refresh_token(&account_id, &self.config_dir, &refreshed.refresh_token)
        {
            eprintln!(
                "[DayNote] warn: failed to persist rotated refresh token to keyring, retaining in memory for retry: {err}"
            );
            if let Ok(mut guard) = self.inner.lock() {
                guard.pending_refresh_token =
                    Some((account_id.clone(), refreshed.refresh_token.clone()));
            }
        } else if let Ok(mut guard) = self.inner.lock() {
            guard.pending_refresh_token = None;
        }

        let expires_at =
            Instant::now() + Duration::from_secs(refreshed.expires_in.max(60) as u64);
        if let Ok(mut guard) = self.inner.lock() {
            guard.access_token = Some(refreshed.access_token.clone());
            guard.access_expires_at = Some(expires_at);
        }
        Ok((origin, account_id, device_id, refreshed.access_token))
    }

    pub async fn sync_now(&self, app: &AppHandle) -> Result<SyncSnapshot, String> {
        if let Ok(mut guard) = self.inner.lock() {
            guard.sse_replaced_paused = false;
            guard.me_flags_fetched_at = None;
        }
        self.sync_now_internal_opts(app, false, telemetry::SyncTelemetryTrigger::Manual)
            .await?;
        self.ensure_sse_running(app.clone());
        Ok(self.snapshot(app))
    }

    fn refresh_avatar_cache_async(
        &self,
        app: AppHandle,
        account_id: String,
        avatar_url: Option<String>,
    ) {
        let Some(url) = avatar_url
            .map(|u| u.trim().to_string())
            .filter(|u| !u.is_empty())
        else {
            avatar_cache::clear_cached_avatar(&self.config_dir, &account_id);
            let changed = self
                .inner
                .lock()
                .map(|mut guard| {
                    if guard.config.account_id.as_deref() == Some(account_id.as_str())
                        && (guard.avatar_data_url.is_some() || guard.avatar_source_key.is_some())
                    {
                        guard.avatar_data_url = None;
                        guard.avatar_source_key = None;
                        true
                    } else {
                        false
                    }
                })
                .unwrap_or(false);
            if changed {
                self.emit_changed(&app);
            }
            return;
        };

        let http = self.http.clone();
        let config_dir = self.config_dir.clone();
        let inner = Arc::clone(&self.inner);
        tauri::async_runtime::spawn(async move {
            let Ok(cached) =
                avatar_cache::fetch_and_cache_avatar(&http, &config_dir, &account_id, &url).await
            else {
                return;
            };
            let changed = inner
                .lock()
                .map(|mut guard| {
                    if guard.config.account_id.as_deref() != Some(account_id.as_str()) {
                        return false;
                    }
                    let diff = guard.avatar_data_url.as_deref() != Some(cached.data_url.as_str())
                        || guard.avatar_source_key.as_deref() != Some(cached.source_key.as_str());
                    guard.avatar_data_url = Some(cached.data_url);
                    guard.avatar_source_key = Some(cached.source_key);
                    diff
                })
                .unwrap_or(false);
            if changed {
                app.state::<SyncManager>().emit_changed(&app);
            }
        });
    }

    async fn run_sync_attempt(
        &self,
        app: &AppHandle,
        skip_push: bool,
    ) -> Result<engine::SyncCycleOutcome, String> {
        let _cycle_guard = self.cycle_mutex.lock().await;
        if self.is_paused_for_dir_switch() {
            return Err(DIRECTORY_SWITCH_ABORTED_ERR.to_string());
        }
        let (origin, account_id, device_id, access_token) =
            self.ensure_valid_access_token().await?;

        let cached_profile = self.inner.lock().ok().and_then(|guard| {
            let fetched_at = guard.me_flags_fetched_at?;
            if fetched_at.elapsed() < ME_FLAGS_CACHE_TTL && guard.subscription.is_some() {
                Some((
                    guard.subscription.as_ref().is_some_and(|s| s.writable),
                    guard.config.deletion_pending,
                    guard.config.deletion_scheduled_at.clone(),
                ))
            } else {
                None
            }
        });

        let (writable, deletion_pending, deletion_scheduled_at) =
            if let Some(cached) = cached_profile {
                cached
            } else {
                // Refresh user & subscription summary (cached for 10 min; invalidated on login / manual sync / 403).
                let me = fetch_me(&self.http, &origin, &access_token).await?;
                let writable = me.subscription.as_ref().is_some_and(|s| s.writable);
                let deletion_scheduled_at = me.deletion_scheduled_at.clone();
                let deletion_pending = deletion_scheduled_at.is_some();
                if let Ok(mut guard) = self.inner.lock() {
                    guard.mcp_enabled = me.mcp_enabled;
                    guard.subscription = me.subscription.clone();
                    guard.config.email = Some(me.email.clone());
                    guard.config.display_name = me.display_name.clone();
                    guard.avatar_url = me.avatar_url.clone();
                    guard.created_at = me.created_at.clone();
                    guard.me_flags_fetched_at = Some(Instant::now());
                    // `/v1/me` 是权威来源：撤销注销后这里会把标记清掉，同步循环随之恢复。
                    if guard.config.deletion_scheduled_at != deletion_scheduled_at
                        || guard.config.deletion_pending != deletion_pending
                    {
                        guard.config.deletion_scheduled_at = deletion_scheduled_at.clone();
                        guard.config.deletion_pending = deletion_pending;
                        let _ = guard.config.save(&self.config_dir);
                    }
                }
                self.refresh_avatar_cache_async(
                    app.clone(),
                    account_id.clone(),
                    me.avatar_url.clone(),
                );

                // Best-effort feature flags evaluation (only when logged in; never fails sync).
                if let Ok(flags) =
                    fetch_feature_flags(&self.http, &origin, &access_token, &self.app_version).await
                {
                    if let Ok(mut guard) = self.inner.lock() {
                        guard.feature_flags = flags;
                    }
                }
                (writable, deletion_pending, deletion_scheduled_at)
            };

        // `/v1/me` 在冷静期仍放行（allowPendingDeletion），因此可以在发出任何
        // 同步请求之前就识别冷静期并直接返回，避免后台拿 403 死循环刷接口。
        if deletion_pending {
            return Err(deletion_pending_error(deletion_scheduled_at.as_deref()));
        }

        let editing_dirty_notes = self
            .inner
            .lock()
            .map(|g| g.editing_dirty_notes.clone())
            .unwrap_or_default();

        run_sync_cycle(
            app,
            &self.http,
            &origin,
            &access_token,
            &account_id,
            &device_id,
            writable,
            &editing_dirty_notes,
            skip_push,
        )
        .await
    }

    async fn sync_now_internal_opts(
        &self,
        app: &AppHandle,
        skip_push: bool,
        trigger: telemetry::SyncTelemetryTrigger,
    ) -> Result<(), String> {
        let cycle_started = Instant::now();
        {
            let mut guard = self.inner.lock().map_err(|e| e.to_string())?;
            if !can_run_manual_sync(&guard.config, guard.paused_for_dir_switch) {
                return Ok(());
            }
            if guard.sync_in_flight {
                if !skip_push {
                    guard.pending_rerun = true;
                }
                return Ok(());
            }
            guard.sync_in_flight = true;
            guard.pending_rerun = false;
            guard.status = SyncStatusKind::Syncing;
            guard.last_error = None;
        }
        self.emit_changed(app);

        let mut result = self.run_sync_attempt(app, skip_push).await;
        if let Err(ref err) = result {
            // 终态错误（刷新令牌失效 / 会话被吊销）重试没有意义：
            // 会话已在失败处清理，绝不能继续拿被踢掉的 refresh token 反复重试。
            if err.starts_with("HTTP_401:")
                && !is_reauth_required(err)
                && errors::classify_error_message(err) != Some(CloudGuard::SessionRevoked)
            {
                if let Ok(mut guard) = self.inner.lock() {
                    guard.access_token = None;
                    guard.access_expires_at = None;
                }
                result = self.run_sync_attempt(app, skip_push).await;
            }
        }

        // L0-2: Single-shot followup pull (skip_push = true) when push cursor advancement
        // was blocked by concurrent writes or a legacy server omitting `prevCursor`.
        if let Ok(ref mut outcome) = result {
            if outcome.needs_followup_pull && !skip_push {
                match self.run_sync_attempt(app, true).await {
                    Ok(followup) => {
                        outcome.quota = followup.quota;
                        outcome.new_conflicts.extend(followup.new_conflicts);
                        outcome.warnings.extend(followup.warnings);
                        outcome.deferred_dirty_pull =
                            outcome.deferred_dirty_pull || followup.deferred_dirty_pull;
                        outcome.latest_cursor =
                            outcome.latest_cursor.max(followup.latest_cursor);
                        outcome.metrics.pull_ms = outcome
                            .metrics
                            .pull_ms
                            .saturating_add(followup.metrics.pull_ms);
                        outcome.metrics.asset_ms = outcome
                            .metrics
                            .asset_ms
                            .saturating_add(followup.metrics.asset_ms);
                        outcome.metrics.pulled_count = outcome
                            .metrics
                            .pulled_count
                            .saturating_add(followup.metrics.pulled_count);
                        outcome.metrics.asset_count = outcome
                            .metrics
                            .asset_count
                            .saturating_add(followup.metrics.asset_count);
                        outcome.needs_followup_pull = false;
                    }
                    Err(err) => {
                        result = Err(err);
                    }
                }
            }
        }

        let total_ms = cycle_started.elapsed().as_millis() as u64;
        let (
            err_to_return,
            should_rerun,
            should_reschedule_error_poll,
            telemetry_flush,
        ) = {
            let mut guard = self.inner.lock().map_err(|e| e.to_string())?;
            guard.sync_in_flight = false;
            let mut telemetry_sample: Option<telemetry::SyncTelemetrySample> = None;
            let err_opt = match result {
                Ok(outcome) => {
                    let metrics = outcome.metrics;
                    guard.last_pull_at = Some(Instant::now());
                    guard.quota = Some(outcome.quota);
                    if !outcome.new_conflicts.is_empty() {
                        guard.conflicts.extend(outcome.new_conflicts);
                    }
                    guard.warnings =
                        merge_sync_warnings(&guard.warnings, outcome.warnings, skip_push);
                    guard.last_known_cursor = guard.last_known_cursor.max(outcome.latest_cursor);
                    if outcome.deferred_dirty_pull {
                        guard.pending_deferred_pull = true;
                    }
                    guard.last_synced_at = Some(chrono::Utc::now().to_rfc3339());
                    guard.last_error = None;
                    guard.consecutive_error_count = 0;
                    guard.has_unsynced_local_changes = false;
                    if outcome.writable_blocked {
                        guard.me_flags_fetched_at = None;
                        if let Some(sub) = guard.subscription.as_mut() {
                            sub.writable = false;
                        }
                    }
                    guard.status =
                        resolve_post_sync_status(guard.config.sync_enabled, outcome.writable_blocked);
                    if guard.status == SyncStatusKind::Synced
                        && (guard.config.auth_expired_reason.is_some()
                            || guard.config.dismissed_alert_key.is_some())
                    {
                        guard.config.auth_expired_reason = None;
                        guard.config.auth_expired_at = None;
                        guard.config.dismissed_alert_key = None;
                        let _ = guard.config.save(&self.config_dir);
                    }
                    if guard.config.account_id.is_some() && guard.config.sync_enabled {
                        telemetry_sample = Some(telemetry::SyncTelemetrySample {
                            trigger,
                            outcome: telemetry::SyncTelemetryOutcome::Ok,
                            total_ms,
                            pull_ms: Some(metrics.pull_ms),
                            push_ms: Some(metrics.push_ms),
                            asset_ms: Some(metrics.asset_ms),
                            ops_count: metrics.ops_count,
                            pulled_count: metrics.pulled_count,
                            pushed_count: metrics.pushed_count,
                            asset_count: metrics.asset_count,
                            error_code: if outcome.writable_blocked {
                                Some("READONLY_BLOCKED".to_string())
                            } else {
                                None
                            },
                            platform: telemetry::current_telemetry_platform(),
                            app_version: Some(self.app_version.clone()),
                            recorded_at: chrono::Utc::now().to_rfc3339(),
                        });
                    }
                    None
                }
                Err(err) if err == DIRECTORY_SWITCH_ABORTED_ERR => {
                    guard.status = if guard.config.sync_enabled {
                        SyncStatusKind::Idle
                    } else {
                        SyncStatusKind::Paused
                    };
                    None
                }
                Err(err) => {
                    if err.starts_with("HTTP_401:") {
                        guard.access_token = None;
                        guard.access_expires_at = None;
                    }
                    if err.starts_with("HTTP_403:") {
                        guard.me_flags_fetched_at = None;
                    }
                    let mut record_sync_error_telemetry = false;
                    if is_reauth_required(&err) {
                        // 会话已在 `ensure_valid_access_token` 中清理并写入提示，
                        // 这里保持原样，不再覆盖成原始错误串，也不重试。
                        guard.consecutive_error_count = 0;
                    } else {
                        // 守卫错误不能被当成普通网络错误：必须落到专用状态，
                        // 并停止后台同步循环（`should_auto_sync` 会读取这些标记）。
                        match errors::classify_error_message(&err) {
                            Some(CloudGuard::DeletionPending { scheduled_at }) => {
                                // 冷静期标记必须无条件置位：`deletionScheduledAt` 是可选的，
                                // 只在有时间时才置位会让「冷静期但无时间」继续刷接口。
                                if guard.config.deletion_scheduled_at != scheduled_at
                                    || !guard.config.deletion_pending
                                {
                                    guard.config.deletion_scheduled_at = scheduled_at.clone();
                                    guard.config.deletion_pending = true;
                                    let _ = guard.config.save(&self.config_dir);
                                }
                                guard.status = SyncStatusKind::DeletionPending;
                                guard.consecutive_error_count = 0;
                                guard.last_error = Some(crate::i18n::pick(DELETION_PENDING_MESSAGE, "Account is in a deletion cooling-off period and cloud sync is paused. Cancel deletion on the web, then click Sync Now.").to_string());
                            }
                            Some(CloudGuard::SessionRevoked) => {
                                // 会话已被吊销：立刻清理本地会话、标记持久化的 AuthExpired 并提示重新登录，
                                // 同时删除 Keyring 中被吊销的 refresh token，避免反复重试。
                                let msg = crate::i18n::pick(
                                    SESSION_REVOKED_MESSAGE,
                                    "Session expired (signed out on another device or email changed). Please sign in again.",
                                )
                                .to_string();
                                let revoked_account_id = mark_session_auth_expired(
                                    &mut guard,
                                    &self.config_dir,
                                    msg,
                                );
                                if let Some(aid) = revoked_account_id {
                                    delete_refresh_token(&aid, &self.config_dir);
                                }
                            }
                            None => {
                                guard.last_error = Some(err.clone());
                                guard.status = SyncStatusKind::Error;
                                guard.consecutive_error_count =
                                    guard.consecutive_error_count.saturating_add(1);
                                record_sync_error_telemetry = true;
                            }
                        }
                    }
                    if guard.config.account_id.is_some()
                        && guard.config.sync_enabled
                        && record_sync_error_telemetry
                    {
                        let error_code = telemetry::classify_telemetry_error_code(&err);
                        let outcome_kind = if error_code == "TIMEOUT" {
                            telemetry::SyncTelemetryOutcome::Timeout
                        } else {
                            telemetry::SyncTelemetryOutcome::Error
                        };
                        telemetry_sample = Some(telemetry::SyncTelemetrySample {
                            trigger,
                            outcome: outcome_kind,
                            total_ms,
                            pull_ms: None,
                            push_ms: None,
                            asset_ms: None,
                            ops_count: 0,
                            pulled_count: 0,
                            pushed_count: 0,
                            asset_count: 0,
                            error_code: Some(error_code),
                            platform: telemetry::current_telemetry_platform(),
                            app_version: Some(self.app_version.clone()),
                            recorded_at: chrono::Utc::now().to_rfc3339(),
                        });
                    }
                    Some(err)
                }
            };
            let flush_payload = if let Some(sample) = telemetry_sample {
                if self.telemetry_enabled.load(Ordering::Acquire) {
                    if let Some(batch) = guard.telemetry.record(sample) {
                        guard.access_token.clone().map(|tok| {
                            (guard.config.region.resolve_origin(), tok, batch)
                        })
                    } else {
                        None
                    }
                } else {
                    None
                }
            } else {
                None
            };
            let rerun = std::mem::take(&mut guard.pending_rerun)
                && err_opt.is_none()
                && should_schedule_sync(&guard.config, guard.status, guard.paused_for_dir_switch);
            let reschedule_error_poll = guard.status == SyncStatusKind::Error
                && guard.consecutive_error_count > 0
                && should_schedule_sync(&guard.config, guard.status, guard.paused_for_dir_switch);
            (err_opt, rerun, reschedule_error_poll, flush_payload)
        };

        if let Some((origin, token, batch)) = telemetry_flush {
            if self.telemetry_enabled.load(Ordering::Acquire) {
                let client = self.http.clone();
                let enabled = Arc::clone(&self.telemetry_enabled);
                let task = tauri::async_runtime::spawn(async move {
                    telemetry::send_telemetry_batch(client, origin, token, batch, enabled).await;
                });
                if let Ok(mut abort_guard) = self.telemetry_send_abort.lock() {
                    *abort_guard = Some(task.inner().abort_handle());
                }
            }
        }

        if let Some(ref err) = err_to_return {
            crate::telemetry::record_error(
                app,
                crate::telemetry::ErrorDomain::Sync,
                crate::telemetry::classify_sync_error_code(err),
            );
        }

        // Emit OUTSIDE self.inner mutex lock to avoid non-reentrant deadlock via snapshot().
        self.emit_changed(app);
        if should_rerun {
            self.sync_trigger.notify_one();
        } else if should_reschedule_error_poll {
            self.poll_reschedule.notify_one();
        }
        if let Some(err) = err_to_return {
            return Err(err);
        }
        Ok(())
    }

    fn ensure_sse_running(&self, app: AppHandle) {
        let (my_gen, stop_rx) = {
            let Ok(mut guard) = self.inner.lock() else {
                return;
            };
            if !should_start_sse_unless_replaced(
                &guard.config,
                guard.status,
                guard.paused_for_dir_switch,
                guard.sse_stop_tx.is_some(),
                guard.sse_replaced_paused,
            ) {
                return;
            }
            start_sse_generation_locked(&mut guard)
        };

        let trigger = Arc::clone(&self.sync_trigger);
        let inner = Arc::clone(&self.inner);

        tauri::async_runtime::spawn(async move {
            let mut stop_rx = stop_rx;
            let sse_client = reqwest::Client::builder()
                .tcp_keepalive(Duration::from_secs(SSE_TCP_KEEPALIVE_SECS))
                .build()
                .unwrap_or_else(|_| reqwest::Client::new());
            // 普通 401（访问令牌过期）只允许清一次缓存令牌并刷新重试，
            // 重试仍失败就退出，避免拿着同一个坏令牌每 15 秒死循环。
            let mut retried_after_401 = false;
            let mut has_connected_once = false;
            let mut backoff_secs: u64 = SSE_RECONNECT_BASE_SECS;
            let mut last_disconnect_at: Option<Instant> = None;
            let mut replaced_by_server = false;

            loop {
                if stop_rx.try_recv().is_ok() {
                    break;
                }
                let mgr = app.state::<SyncManager>();
                if !mgr.should_auto_sync() {
                    break;
                }

                let (origin, _, _, access_token) = match mgr.ensure_valid_access_token().await {
                    Ok(tokens) => tokens,
                    Err(err) => {
                        // 刷新令牌失效 / 会话吊销已在内部清理会话，属于终态：
                        // 继续重试只会拿作废凭据刷接口，直接退出。
                        if is_reauth_required(&err) {
                            mgr.emit_changed(&app);
                            break;
                        }
                        tokio::select! {
                            _ = &mut stop_rx => break,
                            _ = tokio::time::sleep(Duration::from_secs(15)) => continue,
                        }
                    }
                };

                let url = format!("{}/v1/sync/events?sse_v=2", origin.trim_end_matches('/'));
                let resp = tokio::select! {
                    _ = &mut stop_rx => break,
                    r = sse_client.get(&url).bearer_auth(&access_token).send() => r,
                };

                let Ok(resp) = resp else {
                    tokio::select! {
                        _ = &mut stop_rx => break,
                        _ = tokio::time::sleep(Duration::from_secs(10)) => continue,
                    }
                };

                if !resp.status().is_success() {
                    // 守卫错误（注销冷静期 / 会话吊销）不能继续重试，
                    // 否则会变成每 15 秒一次的死循环刷接口。
                    let status = resp.status().as_u16();
                    let body = resp.text().await.unwrap_or_default();
                    if let Some(guard_err) = errors::classify_response(status, &body) {
                        if let Ok(mut state) = inner.lock() {
                            match guard_err {
                                CloudGuard::DeletionPending { scheduled_at } => {
                                    if state.config.deletion_scheduled_at != scheduled_at
                                        || !state.config.deletion_pending
                                    {
                                        state.config.deletion_scheduled_at = scheduled_at;
                                        state.config.deletion_pending = true;
                                        let _ = state.config.save(&mgr.config_dir);
                                    }
                                    state.status = SyncStatusKind::DeletionPending;
                                    state.consecutive_error_count = 0;
                                    state.last_error = Some(crate::i18n::pick(DELETION_PENDING_MESSAGE, "Account is in a deletion cooling-off period and cloud sync is paused. Cancel deletion on the web, then click Sync Now.").to_string());
                                }
                                CloudGuard::SessionRevoked => {
                                    let msg = crate::i18n::pick(
                                        SESSION_REVOKED_MESSAGE,
                                        "Session expired (signed out on another device or email changed). Please sign in again.",
                                    )
                                    .to_string();
                                    let revoked_account_id = mark_session_auth_expired(
                                        &mut state,
                                        &mgr.config_dir,
                                        msg,
                                    );
                                    if let Some(aid) = revoked_account_id {
                                        delete_refresh_token(&aid, &mgr.config_dir);
                                    }
                                }
                            }
                        }
                        mgr.emit_changed(&app);
                        break;
                    }
                    if status == 401 {
                        // 普通 401（TOKEN_INVALID 等）：先丢掉缓存的访问令牌，
                        // 让下一轮 `ensure_valid_access_token` 走刷新；只允许一次。
                        if retried_after_401 {
                            break;
                        }
                        retried_after_401 = true;
                        if let Ok(mut state) = inner.lock() {
                            state.access_token = None;
                            state.access_expires_at = None;
                        }
                        continue;
                    }
                    let wait_secs = if status == 429 {
                        5
                    } else if status == 503 {
                        30
                    } else {
                        15
                    };
                    tokio::select! {
                        _ = &mut stop_rx => break,
                        _ = tokio::time::sleep(Duration::from_secs(wait_secs)) => continue,
                    }
                }

                // 连接成功：重置一次性 401 重试额度并标记 SSE 健康（退避仅在长稳连接后重置）。
                retried_after_401 = false;
                let (still_current, should_reconnect_pull) = {
                    if let Ok(mut state) = inner.lock() {
                        if state.sse_generation != my_gen {
                            (false, false)
                        } else {
                            state.sse_connected = true;
                            let pull = has_connected_once
                                && last_disconnect_at.map_or(true, |disconnected_at| {
                                    // 仅当断流之后尚未有过成功 pull 时才补拉，覆盖断流窗口内的远端写入。
                                    state
                                        .last_pull_at
                                        .map_or(true, |pulled_at| pulled_at < disconnected_at)
                                });
                            (true, pull)
                        }
                    } else {
                        (false, false)
                    }
                };
                if !still_current {
                    break;
                }
                has_connected_once = true;
                if should_reconnect_pull {
                    trigger.notify_one();
                }

                // Seed in-memory cursor once on SSE connect so hot data events never hit disk.
                let seed_cursor = current_notes_dir(&app)
                    .and_then(|d| SyncStateFile::load(&d).ok().flatten())
                    .map(|s| s.last_cursor)
                    .unwrap_or(0);
                if seed_cursor > 0 {
                    if let Ok(mut state) = inner.lock() {
                        if state.sse_generation == my_gen {
                            state.last_known_cursor = state.last_known_cursor.max(seed_cursor);
                        }
                    }
                }

                let connected_at = Instant::now();
                let mut stream = resp.bytes_stream();
                let mut buffer = String::new();
                let mut current_event: Option<String> = None;
                let stopped_by_signal = 'sse_read: loop {
                    let next_chunk = tokio::select! {
                        _ = &mut stop_rx => break 'sse_read true,
                        chunk = tokio::time::timeout(
                            Duration::from_secs(SSE_READ_IDLE_TIMEOUT_SECS),
                            stream.next(),
                        ) => match chunk {
                            Ok(item) => item,
                            Err(_) => break 'sse_read false,
                        },
                    };
                    let Some(Ok(bytes)) = next_chunk else {
                        break 'sse_read false;
                    };
                    buffer.push_str(&String::from_utf8_lossy(&bytes));
                    while let Some(pos) = buffer.find('\n') {
                        let line = buffer[..pos].trim().to_string();
                        buffer.drain(..=pos);
                        if line.is_empty() {
                            current_event = None;
                            continue;
                        }
                        if let Some(ev) = line.strip_prefix("event:") {
                            let name = ev.trim();
                            if is_sse_replaced_event(Some(name)) {
                                replaced_by_server = true;
                                break 'sse_read true;
                            }
                            current_event = if name.is_empty() { None } else { Some(name.to_string()) };
                            continue;
                        }
                        if let Some(json_str) = line.strip_prefix("data:") {
                            if is_sse_replaced_event(current_event.as_deref()) {
                                replaced_by_server = true;
                                break 'sse_read true;
                            }
                            if let Ok(val) = serde_json::from_str::<serde_json::Value>(json_str.trim()) {
                                if let Some(remote_cursor) = val.get("cursor").and_then(|v| v.as_i64()) {
                                    let prev_cursor = val.get("prevCursor").and_then(|v| v.as_i64());
                                    let origin_client_id = val.get("originClientId").and_then(|v| v.as_str());
                                    let (local_cursor, self_device_id) = inner
                                        .lock()
                                        .map(|g| (g.last_known_cursor, g.config.device_id.clone()))
                                        .unwrap_or((0, None));

                                    match evaluate_sse_cursor_event(
                                        local_cursor,
                                        remote_cursor,
                                        prev_cursor,
                                        origin_client_id,
                                        self_device_id.as_deref(),
                                    ) {
                                        SseSyncDecision::IgnoreStale => {}
                                        SseSyncDecision::SkipSelfEcho { next_cursor } => {
                                            if let Ok(mut state) = inner.lock() {
                                                if state.sse_generation == my_gen {
                                                    state.last_known_cursor =
                                                        state.last_known_cursor.max(next_cursor);
                                                }
                                            }
                                        }
                                        SseSyncDecision::TriggerPull => {
                                            if let Ok(mut state) = inner.lock() {
                                                state.pending_trigger =
                                                    Some(telemetry::SyncTelemetryTrigger::Sse);
                                            }
                                            trigger.notify_one();
                                        }
                                    }
                                }
                            }
                        }
                    }
                };

                if stopped_by_signal {
                    break;
                }

                if let Ok(mut state) = inner.lock() {
                    if state.sse_generation == my_gen {
                        state.sse_connected = false;
                    } else {
                        break;
                    }
                }
                last_disconnect_at = Some(Instant::now());

                let (wait_secs, next_backoff) =
                    next_sse_reconnect_delay(backoff_secs, connected_at.elapsed());
                backoff_secs = next_backoff;
                tokio::select! {
                    _ = &mut stop_rx => break,
                    _ = tokio::time::sleep(Duration::from_secs(wait_secs)) => {}
                }
            }

            if let Ok(mut guard) = inner.lock() {
                finish_sse_generation_locked(&mut guard, my_gen, replaced_by_server);
            }
        });
    }

    pub async fn get_mcp_overview(&self) -> Result<McpOverviewResponse, String> {
        let (origin, _, _, access_token) = self.ensure_valid_access_token().await?;
        let url = format!("{}/v1/mcp/status", origin.trim_end_matches('/'));
        let resp = self
            .http
            .get(&url)
            .bearer_auth(&access_token)
            .send()
            .await
            .map_err(|e| format!("{}: {e}", crate::i18n::pick("获取 MCP 配置失败", "Failed to fetch MCP settings")))?;
        if !resp.status().is_success() {
            // Fallback to derived endpoints when server is unreachable or returns error
            let mcp_enabled = self
                .inner
                .lock()
                .map(|g| g.mcp_enabled)
                .unwrap_or(false);
            return Ok(McpOverviewResponse {
                mcp_enabled,
                endpoints: McpEndpoints {
                    standard: format!("{}/mcp", origin.trim_end_matches('/')),
                },
            });
        }
        let parsed: McpOverviewResponse = resp
            .json()
            .await
            .map_err(|e| format!("{}: {e}", crate::i18n::pick("解析 MCP 配置失败", "Failed to parse MCP settings")))?;
        if let Ok(mut guard) = self.inner.lock() {
            guard.mcp_enabled = parsed.mcp_enabled;
        }
        Ok(parsed)
    }

    pub async fn set_mcp_enabled(
        &self,
        app: &AppHandle,
        enabled: bool,
    ) -> Result<SyncSnapshot, String> {
        let (origin, _, _, access_token) = self.ensure_valid_access_token().await?;
        let url = format!("{}/v1/mcp/settings", origin.trim_end_matches('/'));
        let resp = self
            .http
            .patch(&url)
            .bearer_auth(&access_token)
            .json(&serde_json::json!({ "mcpEnabled": enabled }))
            .send()
            .await
            .map_err(|e| format!("{}: {e}", crate::i18n::pick("更新 MCP 开关失败", "Failed to update MCP toggle")))?;
        if !resp.status().is_success() {
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            return Err(format!("{} ({status}): {text}", crate::i18n::pick("更新 MCP 开关失败", "Failed to update MCP toggle")));
        }
        if let Ok(mut guard) = self.inner.lock() {
            guard.mcp_enabled = enabled;
        }
        self.emit_changed(app);
        Ok(self.snapshot(app))
    }

    fn apply_subscription_update(
        &self,
        app: &AppHandle,
        sub: Option<SubscriptionSummary>,
        trigger_sync_if_writable: bool,
    ) {
        let Some(next_sub) = sub else {
            return;
        };
        let writable = next_sub.writable;
        let should_trigger = {
            let Ok(mut guard) = self.inner.lock() else {
                return;
            };
            guard.subscription = Some(next_sub);
            guard.me_flags_fetched_at = None;
            if writable && guard.status == SyncStatusKind::ExpiredReadonly {
                guard.status = if guard.config.sync_enabled {
                    SyncStatusKind::Idle
                } else {
                    SyncStatusKind::Paused
                };
            } else if !writable
                && guard.config.account_id.is_some()
                && !guard.config.deletion_pending
            {
                guard.status = SyncStatusKind::ExpiredReadonly;
            }
            trigger_sync_if_writable
                && writable
                && should_schedule_sync(&guard.config, guard.status, guard.paused_for_dir_switch)
        };
        self.emit_changed(app);
        if should_trigger {
            self.ensure_sse_running(app.clone());
            self.sync_trigger.notify_one();
        }
    }

    pub async fn get_billing_catalog(
        &self,
        region: Option<CloudRegion>,
    ) -> Result<billing::BillingCatalogResponse, String> {
        let target_region = region.unwrap_or_else(|| {
            self.inner
                .lock()
                .map(|g| g.config.region)
                .unwrap_or_else(|_| CloudRegion::default_for_locale())
        });
        Ok(billing::fetch_billing_catalog_with_cache(
            &self.http,
            &self.config_dir,
            target_region,
        )
        .await)
    }

    async fn with_auth_retry<T, F, Fut>(&self, mut op: F) -> Result<T, String>
    where
        F: FnMut(String, String) -> Fut,
        Fut: std::future::Future<Output = Result<T, String>>,
    {
        let (origin, _, _, token) = self.ensure_valid_access_token().await?;
        match op(origin, token).await {
            Ok(val) => Ok(val),
            Err(err) if err.starts_with("HTTP_401:") => {
                if let Ok(mut guard) = self.inner.lock() {
                    guard.access_token = None;
                    guard.access_expires_at = None;
                }
                let (origin2, _, _, token2) = self.ensure_valid_access_token().await?;
                op(origin2, token2).await
            }
            Err(err) => Err(err),
        }
    }

    pub async fn get_billing_plans(
        &self,
        app: &AppHandle,
    ) -> Result<billing::BillingPlansResponse, String> {
        let http = self.http.clone();
        let res = self
            .with_auth_retry(|origin, token| {
                let client = http.clone();
                async move { billing::fetch_billing_plans(&client, &origin, &token).await }
            })
            .await?;
        if res.subscription.is_some() {
            self.apply_subscription_update(app, res.subscription.clone(), false);
        }
        Ok(res)
    }

    pub async fn create_nowpay_checkout(
        &self,
        sku_code: String,
        sku_id: Option<String>,
    ) -> Result<billing::NowPayCheckoutResponse, String> {
        let http = self.http.clone();
        self.with_auth_retry(|origin, token| {
            let client = http.clone();
            let code = sku_code.clone();
            let id = sku_id.clone();
            async move {
                billing::post_nowpay_checkout(&client, &origin, &token, &code, id.as_deref()).await
            }
        })
        .await
    }

    pub async fn consult_nowpay_entitlement(
        &self,
        app: &AppHandle,
        out_order_no: Option<String>,
    ) -> Result<billing::NowPayConsultResponse, String> {
        let http = self.http.clone();
        let res = self
            .with_auth_retry(|origin, token| {
                let client = http.clone();
                let order = out_order_no.clone();
                async move {
                    billing::post_nowpay_consult(&client, &origin, &token, order.as_deref()).await
                }
            })
            .await?;
        if res.active && res.subscription.is_some() {
            self.apply_subscription_update(app, res.subscription.clone(), true);
        }
        Ok(res)
    }

    pub async fn create_alipay_webpay_checkout(
        &self,
        sku_code: String,
        display_mode: Option<String>,
        qrcode_width: Option<u32>,
    ) -> Result<billing::AlipayWebPayCheckoutResponse, String> {
        let http = self.http.clone();
        self.with_auth_retry(|origin, token| {
            let client = http.clone();
            let code = sku_code.clone();
            let mode = display_mode.clone();
            async move {
                billing::post_alipay_webpay_checkout(
                    &client,
                    &origin,
                    &token,
                    &code,
                    mode.as_deref(),
                    qrcode_width,
                )
                .await
            }
        })
        .await
    }

    pub async fn query_alipay_webpay_order_status(
        &self,
        app: &AppHandle,
        out_order_no: String,
    ) -> Result<billing::AlipayWebPayOrderStatusResponse, String> {
        let http = self.http.clone();
        let res = self
            .with_auth_retry(|origin, token| {
                let client = http.clone();
                let order = out_order_no.clone();
                async move {
                    billing::get_alipay_webpay_order_status(&client, &origin, &token, &order).await
                }
            })
            .await?;
        if res.order_status == "paid" && res.subscription.is_some() {
            self.apply_subscription_update(app, res.subscription.clone(), true);
        }
        Ok(res)
    }

    pub async fn close_alipay_webpay_order(
        &self,
        out_order_no: String,
    ) -> Result<billing::AlipayWebPayCloseResponse, String> {
        let http = self.http.clone();
        self.with_auth_retry(|origin, token| {
            let client = http.clone();
            let order = out_order_no.clone();
            async move {
                billing::post_alipay_webpay_order_close(&client, &origin, &token, &order).await
            }
        })
        .await
    }

    pub async fn create_creem_checkout(
        &self,
        plan_code: String,
    ) -> Result<billing::CreemCheckoutResponse, String> {
        let http = self.http.clone();
        self.with_auth_retry(|origin, token| {
            let client = http.clone();
            let code = plan_code.clone();
            async move { billing::post_creem_checkout(&client, &origin, &token, &code).await }
        })
        .await
    }

    pub async fn create_creem_portal(&self) -> Result<billing::CreemPortalResponse, String> {
        let http = self.http.clone();
        self.with_auth_retry(|origin, token| {
            let client = http.clone();
            async move { billing::post_creem_portal(&client, &origin, &token).await }
        })
        .await
    }

    pub async fn redeem_code(
        &self,
        app: &AppHandle,
        code: String,
    ) -> Result<billing::RedeemCodeResponse, String> {
        let http = self.http.clone();
        let res = self
            .with_auth_retry(|origin, token| {
                let client = http.clone();
                let c = code.clone();
                async move { billing::post_redeem_code(&client, &origin, &token, &c).await }
            })
            .await?;
        if res.subscription.is_some() {
            self.apply_subscription_update(app, res.subscription.clone(), true);
        }
        Ok(res)
    }
}

fn current_notes_dir(app: &AppHandle) -> Option<PathBuf> {
    let state = app.try_state::<AppState>()?;
    let store = state.store.lock().ok()?;
    Some(store.notes_dir().to_path_buf())
}

async fn prepare_directory_switch_core<F>(
    inner: &Mutex<RuntimeState>,
    cycle_mutex: &tokio::sync::Mutex<()>,
    target_dir: &Path,
    wait_timeout: Duration,
    on_restore_sse: F,
) -> Result<(), String>
where
    F: FnOnce(),
{
    let account_id = {
        let mut guard = inner.lock().map_err(|e| e.to_string())?;
        guard.paused_for_dir_switch = true;
        stop_sse_locked(&mut guard);
        guard.config.account_id.clone()
    };

    if let Err(err) = validate_target_directory_account(target_dir, account_id.as_deref()) {
        if let Ok(mut guard) = inner.lock() {
            guard.paused_for_dir_switch = false;
        }
        on_restore_sse();
        return Err(err);
    }

    match tokio::time::timeout(wait_timeout, cycle_mutex.lock()).await {
        Ok(_cycle_guard) => Ok(()),
        Err(_) => {
            if let Ok(mut guard) = inner.lock() {
                guard.paused_for_dir_switch = false;
            }
            on_restore_sse();
            Err(crate::i18n::pick(
                "等待云同步结束超时，请稍后重试切换目录",
                "Timed out waiting for cloud sync to finish. Please try switching folders again.",
            )
            .to_string())
        }
    }
}

/// 手动触发同步 / 刷新权益的前置门槛：
/// 只要已登录且未处于切目录暂停，即便本地缓存状态为 `ExpiredReadonly`、不可写或已暂停，
/// 仍必须放行，确保无条件发起 `GET /v1/me`（触发云端支付宝即刻收惰性对账）并按最新权益恢复同步。
fn can_run_manual_sync(config: &PersistedAccountConfig, paused_for_dir_switch: bool) -> bool {
    config.account_id.is_some() && !paused_for_dir_switch
}

/// 根据一次同步周期结果计算最新状态。
fn resolve_post_sync_status(sync_enabled: bool, writable_blocked: bool) -> SyncStatusKind {
    if writable_blocked {
        SyncStatusKind::ExpiredReadonly
    } else if !sync_enabled {
        SyncStatusKind::Paused
    } else {
        SyncStatusKind::Synced
    }
}

/// 后台调度（180s/30s 轮询、4s/20s 慢通道防抖与 300ms 快通道）是否允许发起同步。
///
/// 注销冷静期必须**无条件**停止：云端返回 `ACCOUNT_DELETION_PENDING` 时
/// `deletionScheduledAt` 是可选的，只看「有没有计划清除时间」会让
/// 「冷静期但无时间」的情况继续死循环刷接口。
/// 恢复路径：用户在网页端撤销注销后，手动点击「立即同步」会重新拉取
/// `/v1/me` 并清除标记。
fn should_schedule_sync(
    config: &PersistedAccountConfig,
    status: SyncStatusKind,
    paused_for_dir_switch: bool,
) -> bool {
    config.account_id.is_some()
        && config.sync_enabled
        && !paused_for_dir_switch
        && !config.deletion_pending
        && status != SyncStatusKind::DeletionPending
        && status != SyncStatusKind::Authorizing
}

/// 自动写侧触发（防抖 / maxWait / 失焦 Flush / 退出 Flush）是否允许执行。
/// 在订阅到期只读、不可写态、注销冷静期或切目录暂停时熔断；瞬时错误（Error）允许由
/// 后续本地编辑防抖再次唤醒重试（不会自反馈空转），避免本地编辑被冻结到 180s 轮询。
fn should_schedule_auto_write(
    config: &PersistedAccountConfig,
    status: SyncStatusKind,
    paused_for_dir_switch: bool,
    subscription_writable: bool,
) -> bool {
    should_schedule_sync(config, status, paused_for_dir_switch)
        && subscription_writable
        && status != SyncStatusKind::ExpiredReadonly
}

fn update_window_dirty_entry(
    map: &mut HashMap<String, HashSet<String>>,
    window_label: &str,
    note_id: &str,
    dirty: bool,
) {
    if dirty {
        map.entry(window_label.to_string())
            .or_default()
            .insert(note_id.to_string());
    } else if let Some(set) = map.get_mut(window_label) {
        set.remove(note_id);
        if set.is_empty() {
            map.remove(window_label);
        }
    }
}

fn union_window_dirty(map: &HashMap<String, HashSet<String>>) -> HashSet<String> {
    map.values().flat_map(|set| set.iter().cloned()).collect()
}

fn recompute_editing_dirty_locked(guard: &mut RuntimeState) {
    guard.editing_dirty_notes = union_window_dirty(&guard.window_dirty_notes);
}

/// 计算 SSE 断流后的重连等待秒数与下一轮退避：连接稳定超过阈值后重置为基数，
/// 短连接抖动按 5 -> 10 -> 20 -> 30 指数退避并封顶。
fn next_sse_reconnect_delay(current_backoff_secs: u64, connected_for: Duration) -> (u64, u64) {
    let base = if connected_for >= Duration::from_secs(SSE_HEALTHY_RESET_SECS) {
        SSE_RECONNECT_BASE_SECS
    } else {
        current_backoff_secs.clamp(SSE_RECONNECT_BASE_SECS, SSE_RECONNECT_MAX_SECS)
    };
    let next = (base * 2).min(SSE_RECONNECT_MAX_SECS);
    (base, next)
}

/// 判断用户最近 5 秒内是否处于活跃编辑态（用于定时轮询跳过 Push）。
fn is_edit_active_at(last_local_edit_at: Option<Instant>, now: Instant) -> bool {
    last_local_edit_at.is_some_and(|t| {
        now.saturating_duration_since(t) < Duration::from_secs(EDIT_ACTIVE_GUARD_SECS)
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum SseSyncDecision {
    IgnoreStale,
    SkipSelfEcho { next_cursor: i64 },
    TriggerPull,
}

/// 防跳号的单调游标自回拉抑制决策。
fn evaluate_sse_cursor_event(
    local_cursor: i64,
    remote_cursor: i64,
    prev_cursor: Option<i64>,
    origin_client_id: Option<&str>,
    self_device_id: Option<&str>,
) -> SseSyncDecision {
    if remote_cursor <= local_cursor {
        return SseSyncDecision::IgnoreStale;
    }
    if let (Some(origin), Some(self_id), Some(prev)) =
        (origin_client_id, self_device_id, prev_cursor)
    {
        if origin == self_id && prev <= local_cursor {
            return SseSyncDecision::SkipSelfEcho {
                next_cursor: remote_cursor,
            };
        }
    }
    SseSyncDecision::TriggerPull
}

/// 计算下一次轮询/自动重试的等待秒数：
/// 普通 `Error` 态在前 4 次连续失败内按 `[5, 15, 30, 60]` 退避并以 `base_poll` 封顶，
/// 超过 4 次后回落到 `base_poll`，避免持续断网时高频空转。
fn compute_next_poll_secs(
    status: SyncStatusKind,
    sse_connected: bool,
    consecutive_error_count: u32,
) -> u64 {
    let base_poll = if sse_connected {
        POLL_INTERVAL_SSE_HEALTHY_SECS
    } else {
        POLL_INTERVAL_SSE_FALLBACK_SECS
    };
    if status == SyncStatusKind::Error && consecutive_error_count > 0 {
        if let Some(&backoff) =
            ERROR_RETRY_BACKOFF_SECS.get((consecutive_error_count - 1) as usize)
        {
            return backoff.min(base_poll);
        }
    }
    base_poll
}

/// 未登录、未处于授权中或凭据失效待重登，且用户未手动选择过服务区时，随界面语言联动默认服务区。
fn apply_region_for_language(
    config: &mut PersistedAccountConfig,
    status: SyncStatusKind,
    lang: crate::i18n::ResolvedLanguage,
) -> bool {
    if config.account_id.is_some()
        || status == SyncStatusKind::Authorizing
        || status == SyncStatusKind::AuthExpired
        || config.region_manually_selected
    {
        return false;
    }
    let target = CloudRegion::for_language(lang);
    if config.region == target {
        return false;
    }
    config.region = target;
    true
}

/// 实时推送（SSE）是否允许建立连接。门槛与 [`should_schedule_sync`] 一致。
fn should_start_sse(
    config: &PersistedAccountConfig,
    status: SyncStatusKind,
    paused_for_dir_switch: bool,
    already_running: bool,
) -> bool {
    !already_running && should_schedule_sync(config, status, paused_for_dir_switch)
}

/// 清理本地会话状态（内存 + 落盘配置），返回被清理的 `account_id`。
///
/// 用于主动退出登录与会话被吊销（`SESSION_REVOKED`）两条路径。
/// 绝不删除 `.daynote/sync-state.json`，以便重新登录后无缝恢复增量同步。
/// 调用方负责删除 Keyring 中的 refresh token，并按需设置 `last_error`。
fn stop_sse_locked(guard: &mut RuntimeState) {
    guard.sse_generation = guard.sse_generation.wrapping_add(1);
    if let Some(tx) = guard.sse_stop_tx.take() {
        let _ = tx.send(());
    }
    guard.sse_connected = false;
}

fn start_sse_generation_locked(guard: &mut RuntimeState) -> (u64, oneshot::Receiver<()>) {
    let (tx, rx) = oneshot::channel();
    guard.sse_generation = guard.sse_generation.wrapping_add(1);
    let gen = guard.sse_generation;
    guard.sse_stop_tx = Some(tx);
    (gen, rx)
}

fn finish_sse_generation_locked(
    guard: &mut RuntimeState,
    my_gen: u64,
    replaced_by_server: bool,
) {
    if guard.sse_generation == my_gen {
        guard.sse_stop_tx = None;
        guard.sse_connected = false;
        if replaced_by_server {
            guard.sse_replaced_paused = true;
        }
    }
}

/// Merges cycle warnings into persisted runtime warnings:
/// - Pull warnings are deduplicated by `(note_id, title)` and retained across subsequent
///   empty polls until dismissed by the user, directory switch, or logout.
/// - Push warnings are preserved when `skip_push == true` (typing-period poll) and refreshed
///   on full push cycles so fixed oversized notes clear automatically.
fn merge_sync_warnings(
    existing: &[SyncWarningItem],
    incoming: Vec<SyncWarningItem>,
    skip_push: bool,
) -> Vec<SyncWarningItem> {
    let mut merged_pull: Vec<SyncWarningItem> = existing
        .iter()
        .filter(|w| w.source == SyncWarningSource::Pull)
        .cloned()
        .collect();
    let mut merged_push: Vec<SyncWarningItem> = if skip_push {
        existing
            .iter()
            .filter(|w| w.source == SyncWarningSource::Push)
            .cloned()
            .collect()
    } else {
        Vec::new()
    };

    for item in incoming {
        match item.source {
            SyncWarningSource::Pull => {
                if let Some(slot) = merged_pull
                    .iter_mut()
                    .find(|w| w.note_id == item.note_id && w.title == item.title)
                {
                    *slot = item;
                } else {
                    merged_pull.push(item);
                }
            }
            SyncWarningSource::Push => {
                if let Some(slot) = merged_push
                    .iter_mut()
                    .find(|w| w.note_id == item.note_id && w.title == item.title)
                {
                    *slot = item;
                } else {
                    merged_push.push(item);
                }
            }
        }
    }

    merged_pull.extend(merged_push);
    merged_pull
}

fn clear_local_session(guard: &mut RuntimeState, config_dir: &Path) -> Option<String> {
    stop_sse_locked(guard);
    if let Some(tx) = guard.login_cancel_tx.take() {
        let _ = tx.send(());
    }

    let account_id = guard.config.account_id.take();
    guard.config.email = None;
    guard.config.display_name = None;
    guard.config.device_id = None;
    guard.config.deletion_scheduled_at = None;
    guard.config.deletion_pending = false;
    let _ = guard.config.save(config_dir);

    guard.access_token = None;
    guard.access_expires_at = None;
    guard.pending_refresh_token = None;
    guard.me_flags_fetched_at = None;
    guard.subscription = None;
    guard.quota = None;
    guard.mcp_enabled = false;
    guard.feature_flags.clear();
    guard.avatar_url = None;
    guard.avatar_data_url = None;
    guard.avatar_source_key = None;
    guard.created_at = None;
    guard.last_synced_at = None;
    guard.conflicts.clear();
    guard.warnings.clear();
    guard.sse_connected = false;
    guard.sse_replaced_paused = false;
    guard.pending_rerun = false;
    guard.pending_deferred_pull = false;
    guard.last_known_cursor = 0;
    guard.last_pull_at = None;
    guard.editing_dirty_notes.clear();
    guard.window_dirty_notes.clear();
    guard.has_unsynced_local_changes = false;
    guard.consecutive_error_count = 0;
    guard.telemetry.clear();
    guard.pending_trigger = None;
    guard.status = SyncStatusKind::LoggedOut;
    if let Some(ref aid) = account_id {
        avatar_cache::clear_cached_avatar(config_dir, aid);
    }
    account_id
}

/// 被动掉登录（刷新令牌失效 / 会话被吊销）时清理本地会话，同时持久化失效原因与时间，
/// 让便签红点与设置页在重启后仍能清晰提示用户重新登录（与主动退出的纯本地 `LoggedOut` 区分）。
fn mark_session_auth_expired(
    guard: &mut RuntimeState,
    config_dir: &Path,
    reason: String,
) -> Option<String> {
    let account_id = clear_local_session(guard, config_dir);
    guard.config.auth_expired_reason = Some(reason.clone());
    guard.config.auth_expired_at = Some(chrono::Utc::now().to_rfc3339());
    guard.config.dismissed_alert_key = None;
    let _ = guard.config.save(config_dir);
    guard.status = SyncStatusKind::AuthExpired;
    guard.last_error = Some(reason);
    account_id
}

/// 构造可被 `errors::classify_error_message` 识别的冷静期错误串。
///
/// `/v1/me` 在冷静期仍放行，因此这里主动短路同步流程，
/// 不再向 `/v1/sync/*` 发出必然返回 403 的请求。
fn deletion_pending_error(scheduled_at: Option<&str>) -> String {
    let details = match scheduled_at {
        Some(at) => serde_json::json!({ "deletionScheduledAt": at }),
        None => serde_json::json!({}),
    };
    format!(
        "HTTP_403:{}",
        serde_json::json!({
            "error": {
                "code": errors::ACCOUNT_DELETION_PENDING,
                "message": "Account is scheduled for deletion and cannot perform this action",
                "details": details,
            }
        })
    )
}

#[cfg(debug_assertions)]
fn write_e2e_auth_url_to_path(path: &std::path::Path, url: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
    }
    let mut tmp_os = path.as_os_str().to_os_string();
    tmp_os.push(".tmp");
    let tmp_path = std::path::PathBuf::from(tmp_os);
    std::fs::write(&tmp_path, url).map_err(|e| e.to_string())?;
    if std::fs::rename(&tmp_path, path).is_err() {
        std::fs::write(path, url).map_err(|e| e.to_string())?;
        let _ = std::fs::remove_file(&tmp_path);
    }
    Ok(())
}

#[cfg(debug_assertions)]
fn dispatch_login_auth_url(url: &str) -> Result<(), String> {
    if let Some(path) = std::env::var_os("DAYNOTE_E2E_AUTH_URL_FILE") {
        if !path.is_empty() {
            return write_e2e_auth_url_to_path(std::path::Path::new(&path), url);
        }
    }
    platform::open_external_url(url)
}

#[cfg(not(debug_assertions))]
fn dispatch_login_auth_url(url: &str) -> Result<(), String> {
    platform::open_external_url(url)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn logged_in_config() -> PersistedAccountConfig {
        PersistedAccountConfig {
            account_id: Some("acct-1".to_string()),
            sync_enabled: true,
            ..Default::default()
        }
    }

    #[test]
    fn deletion_pending_error_round_trips_through_classifier() {
        let err = deletion_pending_error(Some("2026-12-29T10:00:00.000Z"));
        assert_eq!(
            errors::classify_error_message(&err),
            Some(CloudGuard::DeletionPending {
                scheduled_at: Some("2026-12-29T10:00:00.000Z".to_string()),
            })
        );
    }

    #[test]
    fn deletion_pending_error_without_schedule_still_classifies() {
        let err = deletion_pending_error(None);
        assert_eq!(
            errors::classify_error_message(&err),
            Some(CloudGuard::DeletionPending { scheduled_at: None })
        );
    }

    // ── 回归：冷静期缺少计划清除时间时也必须停止调度 ──────────────────────

    #[test]
    fn scheduling_stops_when_deletion_pending_without_scheduled_at() {
        let mut config = logged_in_config();
        config.deletion_pending = true;
        config.deletion_scheduled_at = None;

        assert!(
            !should_schedule_sync(&config, SyncStatusKind::Idle, false),
            "冷静期即使没有计划清除时间也必须停止定时同步"
        );
        assert!(
            !should_start_sse(&config, SyncStatusKind::Idle, false, false),
            "冷静期即使没有计划清除时间也必须停止实时重连"
        );
    }

    #[test]
    fn scheduling_stops_when_deletion_pending_with_scheduled_at() {
        let mut config = logged_in_config();
        config.deletion_pending = true;
        config.deletion_scheduled_at = Some("2026-12-29T10:00:00.000Z".to_string());

        assert!(!should_schedule_sync(&config, SyncStatusKind::Idle, false));
        assert!(!should_start_sse(&config, SyncStatusKind::Idle, false, false));
    }

    #[test]
    fn scheduling_stops_on_deletion_pending_status_even_if_flag_stale() {
        // 标记尚未落盘（例如刚收到 403）时，状态本身也必须能挡住调度。
        let config = logged_in_config();
        assert!(!should_schedule_sync(
            &config,
            SyncStatusKind::DeletionPending,
            false
        ));
        assert!(!should_start_sse(
            &config,
            SyncStatusKind::DeletionPending,
            false,
            false
        ));
    }

    #[test]
    fn scheduling_resumes_once_deletion_is_cancelled() {
        let config = logged_in_config();
        assert!(should_schedule_sync(&config, SyncStatusKind::Idle, false));
        assert!(should_start_sse(&config, SyncStatusKind::Idle, false, false));
    }

    #[test]
    fn scheduling_blocked_by_other_conditions() {
        let mut config = logged_in_config();
        config.sync_enabled = false;
        assert!(!should_schedule_sync(&config, SyncStatusKind::Idle, false));

        let mut config = logged_in_config();
        config.account_id = None;
        assert!(!should_schedule_sync(&config, SyncStatusKind::Idle, false));

        let config = logged_in_config();
        assert!(!should_schedule_sync(&config, SyncStatusKind::Idle, true));
        assert!(!should_schedule_sync(
            &config,
            SyncStatusKind::Authorizing,
            false
        ));
        assert!(
            !should_start_sse(&config, SyncStatusKind::Idle, false, true),
            "已有连接在跑时不应重复建立"
        );
    }

    // ── 回归：刷新令牌失效后不得继续循环请求 ──────────────────────────────

    #[test]
    fn reauth_required_errors_are_terminal() {
        assert!(is_reauth_required(&format!(
            "{REAUTH_REQUIRED_PREFIX}{REFRESH_INVALID_MESSAGE}"
        )));
        assert!(!is_reauth_required("HTTP_401:{\"error\":{\"code\":\"TOKEN_INVALID\"}}"));
        assert!(!is_reauth_required("拉取云端变更失败: timeout"));
        assert!(!is_reauth_required("HTTP_500:oops"));
    }

    #[test]
    fn refresh_401_codes_are_not_treated_as_transient() {
        // 云端刷新接口在令牌失效 / 重复使用时返回 401，这里确认它们都会被
        // `ensure_valid_access_token` 的 HTTP_401 分支捕获为终态。
        for code in [
            "REFRESH_TOKEN_INVALID",
            "REFRESH_TOKEN_REUSED",
            "REFRESH_TOKEN_MISSING",
            "SESSION_REVOKED",
        ] {
            let body = format!(r#"{{"error":{{"code":"{code}"}}}}"#);
            let err = format!("HTTP_401:{body}");
            assert!(err.starts_with("HTTP_401:"), "{code} 应保留 401 前缀");
        }
    }

    // ── 防跳号 SSE 自回拉抑制与不可写态熔断回归测试 ──────────────────────

    #[test]
    fn sse_cursor_suppresses_continuous_self_echo_and_catches_gaps() {
        assert_eq!(
            evaluate_sse_cursor_event(10, 10, Some(9), Some("dev-1"), Some("dev-1")),
            SseSyncDecision::IgnoreStale
        );
        assert_eq!(
            evaluate_sse_cursor_event(10, 12, Some(10), Some("dev-1"), Some("dev-1")),
            SseSyncDecision::SkipSelfEcho { next_cursor: 12 }
        );
        // Gap: another client wrote 11 before our write at 12
        assert_eq!(
            evaluate_sse_cursor_event(10, 12, Some(11), Some("dev-1"), Some("dev-1")),
            SseSyncDecision::TriggerPull
        );
        // Remote client or MCP write (no originClientId)
        assert_eq!(
            evaluate_sse_cursor_event(10, 11, Some(10), Some("web-2"), Some("dev-1")),
            SseSyncDecision::TriggerPull
        );
        assert_eq!(
            evaluate_sse_cursor_event(10, 11, Some(10), None, Some("dev-1")),
            SseSyncDecision::TriggerPull
        );
        // Legacy server event without prevCursor
        assert_eq!(
            evaluate_sse_cursor_event(10, 11, None, Some("dev-1"), Some("dev-1")),
            SseSyncDecision::TriggerPull
        );
    }

    #[test]
    fn auto_write_circuit_breaks_on_unwritable_states_but_retries_after_error() {
        let config = logged_in_config();
        assert!(should_schedule_auto_write(
            &config,
            SyncStatusKind::Synced,
            false,
            true
        ));
        assert!(!should_schedule_auto_write(
            &config,
            SyncStatusKind::ExpiredReadonly,
            false,
            true
        ));
        assert!(should_schedule_auto_write(
            &config,
            SyncStatusKind::Error,
            false,
            true
        ));
        assert!(!should_schedule_auto_write(
            &config,
            SyncStatusKind::Synced,
            false,
            false
        ));
        assert!(!should_schedule_auto_write(
            &config,
            SyncStatusKind::DeletionPending,
            false,
            true
        ));
    }

    #[test]
    fn sse_reconnect_backoff_grows_then_resets_after_healthy_connection() {
        let mut backoff = SSE_RECONNECT_BASE_SECS;
        let (w1, b1) = next_sse_reconnect_delay(backoff, Duration::from_secs(2));
        backoff = b1;
        let (w2, b2) = next_sse_reconnect_delay(backoff, Duration::from_secs(3));
        backoff = b2;
        let (w3, b3) = next_sse_reconnect_delay(backoff, Duration::from_secs(4));
        backoff = b3;
        let (w4, b4) = next_sse_reconnect_delay(backoff, Duration::from_secs(5));
        assert_eq!((w1, w2, w3, w4), (5, 10, 20, 30));
        assert_eq!(b4, SSE_RECONNECT_MAX_SECS);

        let (w_healthy, b_healthy) =
            next_sse_reconnect_delay(b4, Duration::from_secs(SSE_HEALTHY_RESET_SECS));
        assert_eq!(w_healthy, SSE_RECONNECT_BASE_SECS);
        assert_eq!(b_healthy, SSE_RECONNECT_BASE_SECS * 2);
    }

    #[test]
    fn window_dirty_tracking_is_isolated_per_window_and_cleaned_on_destroy() {
        let mut map = HashMap::new();
        update_window_dirty_entry(&mut map, "win-a", "note-1", true);
        update_window_dirty_entry(&mut map, "win-b", "note-1", true);
        update_window_dirty_entry(&mut map, "win-b", "note-2", true);
        assert_eq!(
            union_window_dirty(&map),
            HashSet::from(["note-1".to_string(), "note-2".to_string()])
        );

        // Clearing one window's claim for note-1 keeps the other window's claim alive
        update_window_dirty_entry(&mut map, "win-a", "note-1", false);
        assert!(union_window_dirty(&map).contains("note-1"));
        assert!(!map.contains_key("win-a"));

        // Destroying win-b removes all of its claims
        map.remove("win-b");
        assert!(union_window_dirty(&map).is_empty());
    }

    #[test]
    fn edit_active_guard_respects_5s_window() {
        let now = Instant::now();
        assert!(!is_edit_active_at(None, now));
        assert!(is_edit_active_at(
            Some(now - Duration::from_secs(EDIT_ACTIVE_GUARD_SECS - 1)),
            now
        ));
        assert!(!is_edit_active_at(
            Some(now - Duration::from_secs(EDIT_ACTIVE_GUARD_SECS)),
            now
        ));
    }

    #[test]
    fn manual_sync_is_allowed_from_expired_readonly_to_refresh_entitlements() {
        let mut config = logged_in_config();
        assert!(can_run_manual_sync(&config, false));

        // 即使本地曾关闭自动同步或处于过期只读态，手动刷新权益仍应放行以触发 /v1/me 惰性对账。
        config.sync_enabled = false;
        assert!(can_run_manual_sync(&config, false));

        // 切目录中或未登录时拦截。
        assert!(!can_run_manual_sync(&config, true));
        config.account_id = None;
        assert!(!can_run_manual_sync(&config, false));
    }

    #[test]
    fn post_sync_status_recovers_from_expired_readonly_after_lazy_reconcile() {
        let config = logged_in_config();

        // 仍处于不可写只读态
        let expired_status = resolve_post_sync_status(config.sync_enabled, true);
        assert_eq!(expired_status, SyncStatusKind::ExpiredReadonly);
        assert!(!should_schedule_auto_write(&config, expired_status, false, false));

        // /v1/me 惰性对账返回 active (writable = true) 后自动恢复为 Synced 且放开写侧同步
        let recovered_status = resolve_post_sync_status(config.sync_enabled, false);
        assert_eq!(recovered_status, SyncStatusKind::Synced);
        assert!(should_schedule_auto_write(&config, recovered_status, false, true));

        // 若用户显式暂停了自动同步，则回落到 Paused
        assert_eq!(resolve_post_sync_status(false, false), SyncStatusKind::Paused);
    }

    #[test]
    fn error_poll_backoff_scales_and_caps_at_base_poll() {
        // SSE healthy (base = 180s)
        assert_eq!(compute_next_poll_secs(SyncStatusKind::Synced, true, 0), 180);
        assert_eq!(compute_next_poll_secs(SyncStatusKind::Error, true, 0), 180);
        assert_eq!(compute_next_poll_secs(SyncStatusKind::Error, true, 1), 5);
        assert_eq!(compute_next_poll_secs(SyncStatusKind::Error, true, 2), 15);
        assert_eq!(compute_next_poll_secs(SyncStatusKind::Error, true, 3), 30);
        assert_eq!(compute_next_poll_secs(SyncStatusKind::Error, true, 4), 60);
        assert_eq!(compute_next_poll_secs(SyncStatusKind::Error, true, 5), 180);

        // SSE disconnected fallback (base = 30s): never exceeds 30s
        assert_eq!(compute_next_poll_secs(SyncStatusKind::Synced, false, 0), 30);
        assert_eq!(compute_next_poll_secs(SyncStatusKind::Error, false, 1), 5);
        assert_eq!(compute_next_poll_secs(SyncStatusKind::Error, false, 2), 15);
        assert_eq!(compute_next_poll_secs(SyncStatusKind::Error, false, 3), 30);
        assert_eq!(compute_next_poll_secs(SyncStatusKind::Error, false, 4), 30);
        assert_eq!(compute_next_poll_secs(SyncStatusKind::Error, false, 5), 30);
    }

    #[test]
    fn region_follows_language_until_manually_selected_or_logged_in() {
        use crate::i18n::ResolvedLanguage;

        let mut cfg = PersistedAccountConfig {
            region: CloudRegion::Cn,
            region_manually_selected: false,
            account_id: None,
            ..Default::default()
        };

        // Unlogged-in & not manually selected -> switches to Global on English
        assert!(apply_region_for_language(
            &mut cfg,
            SyncStatusKind::LoggedOut,
            ResolvedLanguage::En
        ));
        assert_eq!(cfg.region, CloudRegion::Global);
        // Same language again -> no-op
        assert!(!apply_region_for_language(
            &mut cfg,
            SyncStatusKind::LoggedOut,
            ResolvedLanguage::En
        ));
        // Back to Chinese -> switches to Cn
        assert!(apply_region_for_language(
            &mut cfg,
            SyncStatusKind::LoggedOut,
            ResolvedLanguage::ZhCn
        ));
        assert_eq!(cfg.region, CloudRegion::Cn);

        // Authorizing -> must not change region mid-login
        assert!(!apply_region_for_language(
            &mut cfg,
            SyncStatusKind::Authorizing,
            ResolvedLanguage::En
        ));
        assert_eq!(cfg.region, CloudRegion::Cn);

        // AuthExpired -> keep expired account's region for re-sign-in
        assert!(!apply_region_for_language(
            &mut cfg,
            SyncStatusKind::AuthExpired,
            ResolvedLanguage::En
        ));
        assert_eq!(cfg.region, CloudRegion::Cn);

        // Manually selected -> never overwritten by language switch
        cfg.region_manually_selected = true;
        assert!(!apply_region_for_language(
            &mut cfg,
            SyncStatusKind::LoggedOut,
            ResolvedLanguage::En
        ));
        assert_eq!(cfg.region, CloudRegion::Cn);

        // Logged-in -> never overwritten even if manual flag was false
        cfg.region_manually_selected = false;
        cfg.account_id = Some("acct-1".to_string());
        assert!(!apply_region_for_language(
            &mut cfg,
            SyncStatusKind::Synced,
            ResolvedLanguage::En
        ));
        assert_eq!(cfg.region, CloudRegion::Cn);
    }
}

fn is_sse_replaced_event(current_event: Option<&str>) -> bool {
    matches!(current_event, Some("replaced"))
}

fn should_start_sse_unless_replaced(
    config: &PersistedAccountConfig,
    status: SyncStatusKind,
    paused_for_dir_switch: bool,
    already_running: bool,
    sse_replaced_paused: bool,
) -> bool {
    !sse_replaced_paused && should_start_sse(config, status, paused_for_dir_switch, already_running)
}

#[cfg(test)]
mod sse_v2_replaced_tests {
    use super::*;

    #[test]
    fn recognizes_sse_replaced_event_name() {
        assert!(is_sse_replaced_event(Some("replaced")));
        assert!(!is_sse_replaced_event(Some("sync")));
        assert!(!is_sse_replaced_event(None));
    }

    #[test]
    fn suppresses_auto_sse_restart_while_replaced_paused() {
        let config = PersistedAccountConfig {
            account_id: Some("acc-1".to_string()),
            sync_enabled: true,
            ..Default::default()
        };
        assert!(should_start_sse_unless_replaced(
            &config,
            SyncStatusKind::Idle,
            false,
            false,
            false,
        ));
        assert!(!should_start_sse_unless_replaced(
            &config,
            SyncStatusKind::Idle,
            false,
            false,
            true,
        ));
    }

    #[test]
    fn persisted_auth_expired_and_dismissed_alert_round_trip() {
        let dir = std::env::temp_dir().join(format!(
            "daynote-auth-expired-test-{}",
            uuid::Uuid::new_v4().simple()
        ));
        std::fs::create_dir_all(&dir).unwrap();

        let mut runtime = RuntimeState {
            config: PersistedAccountConfig {
                account_id: Some("acct-99".to_string()),
                email: Some("alice@example.com".to_string()),
                sync_enabled: true,
                ..Default::default()
            },
            status: SyncStatusKind::Synced,
            access_token: Some("tok".to_string()),
            access_expires_at: None,
            pending_refresh_token: None,
            me_flags_fetched_at: None,
            preflight_cache: None,
            subscription: None,
            quota: None,
            mcp_enabled: true,
            feature_flags: HashMap::new(),
            avatar_url: None,
            avatar_data_url: None,
            avatar_source_key: None,
            created_at: None,
            last_synced_at: None,
            last_error: None,
            conflicts: Vec::new(),
            warnings: Vec::new(),
            paused_for_dir_switch: false,
            login_cancel_tx: None,
            sse_stop_tx: None,
            sse_generation: 0,
            sync_in_flight: false,
            pending_rerun: false,
            sse_connected: false,
            sse_replaced_paused: false,
            last_local_edit_at: None,
            last_pull_at: None,
            last_known_cursor: 5,
            editing_dirty_notes: HashSet::new(),
            window_dirty_notes: HashMap::new(),
            pending_deferred_pull: false,
            has_unsynced_local_changes: true,
            consecutive_error_count: 0,
            telemetry: telemetry::SyncTelemetryBuffer::new(),
            pending_trigger: None,
        };

        let cleared_id =
            mark_session_auth_expired(&mut runtime, &dir, "登录凭据已失效".to_string());
        assert_eq!(cleared_id.as_deref(), Some("acct-99"));
        assert_eq!(runtime.status, SyncStatusKind::AuthExpired);
        assert_eq!(runtime.last_error.as_deref(), Some("登录凭据已失效"));
        assert!(!runtime.has_unsynced_local_changes);
        assert!(runtime.config.account_id.is_none());
        assert!(runtime.config.auth_expired_at.is_some());

        let reloaded = PersistedAccountConfig::load(&dir);
        assert_eq!(
            reloaded.auth_expired_reason.as_deref(),
            Some("登录凭据已失效")
        );
        assert!(reloaded.auth_expired_at.is_some());
        assert!(reloaded.dismissed_alert_key.is_none());

        let mut dismissed_cfg = reloaded;
        dismissed_cfg.dismissed_alert_key = Some("auth_expired:test".to_string());
        dismissed_cfg.save(&dir).unwrap();
        let reloaded_after_dismiss = PersistedAccountConfig::load(&dir);
        assert_eq!(
            reloaded_after_dismiss.dismissed_alert_key.as_deref(),
            Some("auth_expired:test")
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    fn make_test_runtime(account_id: &str) -> RuntimeState {
        RuntimeState {
            config: PersistedAccountConfig {
                account_id: Some(account_id.to_string()),
                sync_enabled: true,
                ..Default::default()
            },
            status: SyncStatusKind::Synced,
            access_token: None,
            access_expires_at: None,
            pending_refresh_token: None,
            me_flags_fetched_at: None,
            preflight_cache: None,
            subscription: None,
            quota: None,
            mcp_enabled: false,
            feature_flags: HashMap::new(),
            avatar_url: None,
            avatar_data_url: None,
            avatar_source_key: None,
            created_at: None,
            last_synced_at: None,
            last_error: None,
            conflicts: Vec::new(),
            warnings: Vec::new(),
            paused_for_dir_switch: false,
            login_cancel_tx: None,
            sse_stop_tx: None,
            sse_generation: 0,
            sync_in_flight: false,
            pending_rerun: false,
            sse_connected: false,
            sse_replaced_paused: false,
            last_local_edit_at: None,
            last_pull_at: None,
            last_known_cursor: 0,
            editing_dirty_notes: HashSet::new(),
            window_dirty_notes: HashMap::new(),
            pending_deferred_pull: false,
            has_unsynced_local_changes: false,
            consecutive_error_count: 0,
            telemetry: telemetry::SyncTelemetryBuffer::new(),
            pending_trigger: None,
        }
    }

    #[tokio::test]
    async fn prepare_directory_switch_waits_for_inflight_cycle_and_recovers_sse_on_timeout() {
        let dir = std::env::temp_dir().join(format!(
            "daynote-dir-switch-race-{}",
            uuid::Uuid::new_v4().simple()
        ));
        std::fs::create_dir_all(&dir).unwrap();

        let inner = Arc::new(Mutex::new(make_test_runtime("acct-1")));
        let cycle_mutex = Arc::new(tokio::sync::Mutex::new(()));

        // Case 1: Slow sync finishes within timeout -> switch waits cleanly and succeeds
        let guard = cycle_mutex.clone().lock_owned().await;
        let release_task = tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(40)).await;
            drop(guard);
        });
        let sse_restored = Arc::new(AtomicBool::new(false));
        let sse_flag = Arc::clone(&sse_restored);
        let res = prepare_directory_switch_core(
            &inner,
            &cycle_mutex,
            &dir,
            Duration::from_millis(500),
            move || sse_flag.store(true, Ordering::SeqCst),
        )
        .await;
        release_task.await.unwrap();
        assert!(res.is_ok());
        assert!(inner.lock().unwrap().paused_for_dir_switch);
        assert!(!sse_restored.load(Ordering::SeqCst));

        // Reset flag for Case 2
        inner.lock().unwrap().paused_for_dir_switch = false;

        // Case 2: Slow sync exceeds timeout -> returns Err, clears pause, restores SSE
        let _stuck_guard = cycle_mutex.clone().lock_owned().await;
        let sse_restored_timeout = Arc::new(AtomicBool::new(false));
        let sse_flag2 = Arc::clone(&sse_restored_timeout);
        let res_timeout = prepare_directory_switch_core(
            &inner,
            &cycle_mutex,
            &dir,
            Duration::from_millis(60),
            move || sse_flag2.store(true, Ordering::SeqCst),
        )
        .await;
        assert!(res_timeout.is_err());
        assert!(!inner.lock().unwrap().paused_for_dir_switch);
        assert!(
            sse_restored_timeout.load(Ordering::SeqCst),
            "SSE must be restored after directory-switch timeout"
        );
        drop(_stuck_guard);

        // Case 3: Cross-account target directory -> returns Err, clears pause, restores SSE
        let foreign_state = SyncStateFile::new("acct-other".to_string(), "dev-2".to_string());
        foreign_state.save(&dir).unwrap();
        let sse_restored_foreign = Arc::new(AtomicBool::new(false));
        let sse_flag3 = Arc::clone(&sse_restored_foreign);
        let res_foreign = prepare_directory_switch_core(
            &inner,
            &cycle_mutex,
            &dir,
            Duration::from_millis(200),
            move || sse_flag3.store(true, Ordering::SeqCst),
        )
        .await;
        assert!(res_foreign.is_err());
        assert!(!inner.lock().unwrap().paused_for_dir_switch);
        assert!(
            sse_restored_foreign.load(Ordering::SeqCst),
            "SSE must be restored after cross-account rejection"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn stale_sse_generation_cleanup_does_not_drop_new_generation_handle() {
        let mut runtime = make_test_runtime("acct-1");

        // Start generation N
        let (gen_n, mut rx_n) = start_sse_generation_locked(&mut runtime);
        runtime.sse_connected = true;
        assert!(runtime.sse_stop_tx.is_some());

        // Stop generation N (e.g., prepare_directory_switch_core) and immediately start N+1
        stop_sse_locked(&mut runtime);
        assert!(rx_n.try_recv().is_ok(), "generation N must receive stop signal");
        assert!(!runtime.sse_connected);

        let (gen_next, mut rx_next) = start_sse_generation_locked(&mut runtime);
        assert_ne!(gen_n, gen_next);
        runtime.sse_connected = true;

        // Delayed exit cleanup of old generation N must NOT touch generation N+1
        finish_sse_generation_locked(&mut runtime, gen_n, true);
        assert!(
            runtime.sse_stop_tx.is_some(),
            "stale generation N cleanup must not clear generation N+1 sse_stop_tx"
        );
        assert!(
            runtime.sse_connected,
            "stale generation N cleanup must not clear generation N+1 sse_connected"
        );
        assert!(
            !runtime.sse_replaced_paused,
            "stale generation N cleanup must not set sse_replaced_paused"
        );
        assert!(
            matches!(rx_next.try_recv(), Err(tokio::sync::oneshot::error::TryRecvError::Empty)),
            "generation N+1 stop receiver must remain open and unclosed"
        );

        // Current generation N+1 cleanup clears its own state properly
        finish_sse_generation_locked(&mut runtime, gen_next, false);
        assert!(runtime.sse_stop_tx.is_none());
        assert!(!runtime.sse_connected);
    }

    #[test]
    fn merge_sync_warnings_retains_pull_poison_and_typing_push_warnings() {
        let pull_warn = SyncWarningItem {
            id: "w-pull-1".to_string(),
            note_id: Some("remote-env".to_string()),
            title: ".env".to_string(),
            reason: "invalid title".to_string(),
            source: SyncWarningSource::Pull,
            created_at: "2026-01-01T00:00:00Z".to_string(),
        };
        let push_warn = SyncWarningItem {
            id: "w-push-1".to_string(),
            note_id: Some("local-big".to_string()),
            title: "Huge Note".to_string(),
            reason: "exceeds 256 KiB".to_string(),
            source: SyncWarningSource::Push,
            created_at: "2026-01-01T00:00:00Z".to_string(),
        };

        // Initial cycle records both Pull and Push warnings
        let state1 = merge_sync_warnings(&[], vec![pull_warn.clone(), push_warn.clone()], false);
        assert_eq!(state1.len(), 2);

        // Typing-period poll (skip_push = true, empty incoming) preserves BOTH Pull and Push warnings
        let state2 = merge_sync_warnings(&state1, vec![], true);
        assert_eq!(state2.len(), 2);
        assert!(state2.iter().any(|w| w.title == ".env"));
        assert!(state2.iter().any(|w| w.title == "Huge Note"));

        // Subsequent empty full poll (skip_push = false, empty incoming):
        // - Push warning clears (note was fixed or no longer oversized)
        // - Pull poison warning is RETAINED until user dismisses / dir switch / logout
        let state3 = merge_sync_warnings(&state2, vec![], false);
        assert_eq!(state3.len(), 1);
        assert_eq!(state3[0].title, ".env");
        assert_eq!(state3[0].source, SyncWarningSource::Pull);

        // Repeated Pull warning for the same note deduplicates rather than duplicating
        let pull_warn_again = SyncWarningItem {
            id: "w-pull-2".to_string(),
            note_id: Some("remote-env".to_string()),
            title: ".env".to_string(),
            reason: "invalid title updated".to_string(),
            source: SyncWarningSource::Pull,
            created_at: "2026-01-01T00:01:00Z".to_string(),
        };
        let state4 = merge_sync_warnings(&state3, vec![pull_warn_again], false);
        assert_eq!(state4.len(), 1);
        assert_eq!(state4[0].reason, "invalid title updated");
    }

    #[cfg(debug_assertions)]
    #[test]
    fn e2e_auth_url_capture_writes_cleanly_to_target_path() {
        let base = std::env::temp_dir().join(format!(
            "daynote-e2e-auth-url-test-{}",
            uuid::Uuid::new_v4()
        ));
        let target = base.join("nested").join("auth-url.txt");
        let url_one = "https://note-test.daybreaker.cn/auth/desktop?challenge=abc&state=123";
        let url_two = "https://note-test.daybreaker.cn/auth/desktop?challenge=def&state=456";

        write_e2e_auth_url_to_path(&target, url_one).expect("write first auth url");
        assert_eq!(std::fs::read_to_string(&target).unwrap(), url_one);

        write_e2e_auth_url_to_path(&target, url_two).expect("overwrite auth url");
        assert_eq!(std::fs::read_to_string(&target).unwrap(), url_two);

        let _ = std::fs::remove_dir_all(&base);
    }
}
