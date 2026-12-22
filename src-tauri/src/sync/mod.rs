pub mod assets;
pub mod auth;
pub mod engine;
pub mod errors;
pub mod keyring_store;
pub mod state;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::{oneshot, Notify};

use crate::commands::AppState;
use crate::platform;

use self::auth::{
    fetch_me, logout_session, refresh_session, run_loopback_pkce_login, SubscriptionSummary,
};
use self::engine::{run_sync_cycle, validate_target_directory_account, SyncConflictItem, SyncQuota};
use self::errors::CloudGuard;
use self::keyring_store::{delete_refresh_token, load_refresh_token, save_refresh_token};
use self::state::{
    run_directory_preflight, CloudRegion, PersistedAccountConfig, SyncPreflightReport,
    SyncStateFile,
};

pub const SYNC_CHANGED_EVENT: &str = "daynote://sync-changed";

const LOCAL_DEBOUNCE_SECS: u64 = 2;
const POLL_INTERVAL_SECS: u64 = 30;
const ACCESS_TOKEN_REFRESH_MARGIN_SECS: u64 = 60;

/// 注销冷静期提示文案（账号处于 `ACCOUNT_DELETION_PENDING` 时使用）。
const DELETION_PENDING_MESSAGE: &str =
    "账号正处于注销冷静期，云同步已暂停。请在网页端撤销注销申请后点击「立即同步」恢复。";

/// 会话被吊销提示文案（`SESSION_REVOKED` 时使用）。
const SESSION_REVOKED_MESSAGE: &str =
    "登录状态已失效（账号在其他设备退出或邮箱已更换），请重新登录 DayNote 账号。";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SyncStatusKind {
    LoggedOut,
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
    /// 账号注册时间（ISO 8601）；尚未拉取时为 null。
    pub created_at: Option<String>,
    /// 注销冷静期的计划清除时间（ISO 8601）；未申请注销时为 null。
    pub deletion_scheduled_at: Option<String>,
    pub subscription: Option<SubscriptionSummary>,
    pub quota: Option<SyncQuota>,
    pub mcp_enabled: bool,
    pub last_synced_at: Option<String>,
    pub last_error: Option<String>,
    pub preflight: SyncPreflightReport,
    pub preflight_dismissed: bool,
    pub conflicts: Vec<SyncConflictItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpEndpoints {
    pub standard: String,
    pub gemini: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpOverviewResponse {
    pub mcp_enabled: bool,
    pub endpoints: McpEndpoints,
}

struct RuntimeState {
    config: PersistedAccountConfig,
    status: SyncStatusKind,
    access_token: Option<String>,
    access_expires_at: Option<Instant>,
    subscription: Option<SubscriptionSummary>,
    quota: Option<SyncQuota>,
    mcp_enabled: bool,
    avatar_url: Option<String>,
    created_at: Option<String>,
    last_synced_at: Option<String>,
    last_error: Option<String>,
    conflicts: Vec<SyncConflictItem>,
    paused_for_dir_switch: bool,
    login_cancel_tx: Option<oneshot::Sender<()>>,
    sse_stop_tx: Option<oneshot::Sender<()>>,
    sync_in_flight: bool,
}

pub struct SyncManager {
    config_dir: PathBuf,
    app_version: String,
    http: reqwest::Client,
    inner: Arc<Mutex<RuntimeState>>,
    refresh_lock: Arc<tokio::sync::Mutex<()>>,
    sync_trigger: Arc<Notify>,
    local_change_notify: Arc<Notify>,
}

impl SyncManager {
    pub fn new(app: &AppHandle) -> Self {
        let config_dir = app
            .try_state::<crate::settings::SettingsManager>()
            .map(|m| m.config_dir())
            .unwrap_or_else(|| {
                app.path()
                    .app_config_dir()
                    .unwrap_or_else(|_| std::env::temp_dir().join("DayNote"))
            });
        let config = PersistedAccountConfig::load(&config_dir);
        let logged_in = config.account_id.is_some();
        let initial_status = if !logged_in {
            SyncStatusKind::LoggedOut
        } else if config.deletion_scheduled_at.is_some() {
            // 重启后无需任何网络请求即可展示冷静期横幅，并停止同步循环。
            SyncStatusKind::DeletionPending
        } else if config.sync_enabled {
            SyncStatusKind::Idle
        } else {
            SyncStatusKind::Paused
        };

        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(30))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());

        Self {
            config_dir,
            app_version: app.package_info().version.to_string(),
            http,
            inner: Arc::new(Mutex::new(RuntimeState {
                config,
                status: initial_status,
                access_token: None,
                access_expires_at: None,
                subscription: None,
                quota: None,
                mcp_enabled: false,
                avatar_url: None,
                created_at: None,
                last_synced_at: None,
                last_error: None,
                conflicts: Vec::new(),
                paused_for_dir_switch: false,
                login_cancel_tx: None,
                sse_stop_tx: None,
                sync_in_flight: false,
            })),
            refresh_lock: Arc::new(tokio::sync::Mutex::new(())),
            sync_trigger: Arc::new(Notify::new()),
            local_change_notify: Arc::new(Notify::new()),
        }
    }

    /// Starts background schedulers (2s debounce, 30s fallback poll, SSE on login).
    /// When logged out, ZERO network requests are initiated (100% offline Opt-in).
    pub fn start_background_tasks(&self, app: AppHandle) {
        // 1. 2s local-edit debounce loop
        let debounce_app = app.clone();
        let local_notify = Arc::clone(&self.local_change_notify);
        let sync_trigger = Arc::clone(&self.sync_trigger);
        tauri::async_runtime::spawn(async move {
            loop {
                local_notify.notified().await;
                loop {
                    tokio::select! {
                        _ = local_notify.notified() => continue,
                        _ = tokio::time::sleep(Duration::from_secs(LOCAL_DEBOUNCE_SECS)) => break,
                    }
                }
                let should_sync = {
                    let mgr = debounce_app.state::<SyncManager>();
                    mgr.should_auto_sync()
                };
                if should_sync {
                    sync_trigger.notify_one();
                }
            }
        });

        // 2. Main sync worker (driven by triggers + 30s fallback poll when logged in)
        let worker_app = app.clone();
        let trigger = Arc::clone(&self.sync_trigger);
        tauri::async_runtime::spawn(async move {
            // Initial startup sync ONLY if user already opted in & logged in
            if worker_app.state::<SyncManager>().should_auto_sync() {
                let mgr = worker_app.state::<SyncManager>();
                mgr.ensure_sse_running(worker_app.clone());
                let _ = mgr.sync_now_internal(&worker_app).await;
            }

            loop {
                tokio::select! {
                    _ = trigger.notified() => {}
                    _ = tokio::time::sleep(Duration::from_secs(POLL_INTERVAL_SECS)) => {}
                }
                let mgr = worker_app.state::<SyncManager>();
                if !mgr.should_auto_sync() {
                    continue;
                }
                mgr.ensure_sse_running(worker_app.clone());
                let _ = mgr.sync_now_internal(&worker_app).await;
            }
        });
    }

    fn should_auto_sync(&self) -> bool {
        let Ok(guard) = self.inner.lock() else {
            return false;
        };
        guard.config.account_id.is_some()
            && guard.config.sync_enabled
            && !guard.paused_for_dir_switch
            // 注销冷静期：业务接口全部返回 403，必须停止后台循环，避免死循环刷接口。
            // 恢复路径：用户在网页端撤销注销后，手动点击「立即同步」会重新拉取 /v1/me 并清除标记。
            && guard.config.deletion_scheduled_at.is_none()
            && guard.status != SyncStatusKind::Authorizing
    }

    pub fn notify_local_change(&self) {
        if self.should_auto_sync() {
            self.local_change_notify.notify_one();
        }
    }

    pub fn snapshot(&self, app: &AppHandle) -> SyncSnapshot {
        let notes_dir = current_notes_dir(app);
        let preflight = notes_dir
            .as_deref()
            .map(run_directory_preflight)
            .unwrap_or_default();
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
            created_at: guard.created_at.clone(),
            deletion_scheduled_at: guard.config.deletion_scheduled_at.clone(),
            subscription: guard.subscription.clone(),
            quota: guard.quota.clone(),
            mcp_enabled: guard.mcp_enabled,
            last_synced_at: guard.last_synced_at.clone(),
            last_error: guard.last_error.clone(),
            preflight,
            preflight_dismissed,
            conflicts: guard.conflicts.clone(),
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
                return Err("请先退出当前账号再切换服务区".to_string());
            }
            guard.config.region = region;
            guard.config.save(&self.config_dir)?;
        }
        self.emit_changed(app);
        Ok(self.snapshot(app))
    }

    pub fn set_sync_enabled(&self, app: &AppHandle, enabled: bool) -> Result<SyncSnapshot, String> {
        {
            let mut guard = self.inner.lock().map_err(|e| e.to_string())?;
            guard.config.sync_enabled = enabled;
            guard.config.save(&self.config_dir)?;
            if guard.config.account_id.is_some() {
                if !enabled {
                    guard.status = SyncStatusKind::Paused;
                    if let Some(tx) = guard.sse_stop_tx.take() {
                        let _ = tx.send(());
                    }
                } else if guard.status == SyncStatusKind::Paused {
                    guard.status = SyncStatusKind::Idle;
                }
            }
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

    pub fn start_login(&self, app: &AppHandle) -> Result<SyncSnapshot, String> {
        let (origin, cancel_rx) = {
            let mut guard = self.inner.lock().map_err(|e| e.to_string())?;
            if let Some(prev) = guard.login_cancel_tx.take() {
                let _ = prev.send(());
            }
            let (tx, rx) = oneshot::channel();
            guard.login_cancel_tx = Some(tx);
            guard.status = SyncStatusKind::Authorizing;
            guard.last_error = None;
            (guard.config.region.resolve_origin(), rx)
        };
        self.emit_changed(app);

        let app_handle = app.clone();
        let http = self.http.clone();
        let app_version = self.app_version.clone();
        let inner = Arc::clone(&self.inner);
        let config_dir = self.config_dir.clone();
        let trigger = Arc::clone(&self.sync_trigger);

        tauri::async_runtime::spawn(async move {
            let result = run_loopback_pkce_login(&http, &origin, &app_version, cancel_rx, move |url| {
                platform::open_external_url(url)
            })
            .await;

            match result {
                Ok(exchanged) => {
                    if let Err(err) = save_refresh_token(
                        &exchanged.user.id,
                        &config_dir,
                        &exchanged.refresh_token,
                    ) {
                        if let Ok(mut guard) = inner.lock() {
                            guard.status = SyncStatusKind::LoggedOut;
                            guard.last_error = Some(err);
                            guard.login_cancel_tx = None;
                        }
                    } else if let Ok(mut guard) = inner.lock() {
                        guard.config.account_id = Some(exchanged.user.id.clone());
                        guard.config.email = Some(exchanged.user.email.clone());
                        guard.config.display_name = exchanged.user.display_name.clone();
                        guard.config.device_id = Some(exchanged.device_id.clone());
                        guard.config.deletion_scheduled_at =
                            exchanged.user.deletion_scheduled_at.clone();
                        guard.config.sync_enabled = true;
                        let _ = guard.config.save(&config_dir);

                        guard.access_token = Some(exchanged.access_token);
                        guard.access_expires_at = Some(
                            Instant::now()
                                + Duration::from_secs(exchanged.expires_in.max(60) as u64),
                        );
                        guard.mcp_enabled = exchanged.user.mcp_enabled;
                        guard.avatar_url = exchanged.user.avatar_url.clone();
                        guard.created_at = exchanged.user.created_at.clone();
                        let writable = exchanged
                            .user
                            .subscription
                            .as_ref()
                            .is_some_and(|s| s.writable);
                        guard.subscription = exchanged.user.subscription;
                        guard.status = if exchanged.user.deletion_scheduled_at.is_some() {
                            SyncStatusKind::DeletionPending
                        } else if writable {
                            SyncStatusKind::Idle
                        } else {
                            SyncStatusKind::ExpiredReadonly
                        };
                        guard.last_error = None;
                        guard.login_cancel_tx = None;
                    }
                    let mgr = app_handle.state::<SyncManager>();
                    mgr.emit_changed(&app_handle);
                    mgr.ensure_sse_running(app_handle.clone());
                    trigger.notify_one();
                }
                Err(err) => {
                    if let Ok(mut guard) = inner.lock() {
                        guard.login_cancel_tx = None;
                        guard.status = if guard.config.account_id.is_some() {
                            SyncStatusKind::Idle
                        } else {
                            SyncStatusKind::LoggedOut
                        };
                        if err != "已取消登录" {
                            guard.last_error = Some(err);
                        }
                    }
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
                } else {
                    SyncStatusKind::LoggedOut
                };
            }
        }
        self.emit_changed(app);
        Ok(self.snapshot(app))
    }

    pub async fn logout(&self, app: &AppHandle) -> Result<SyncSnapshot, String> {
        let (origin, account_id) = {
            let mut guard = self.inner.lock().map_err(|e| e.to_string())?;
            let origin = guard.config.region.resolve_origin();
            let account_id = clear_local_session(&mut guard, &self.config_dir);
            guard.last_error = None;
            (origin, account_id)
        };

        // Revoke token on server & delete from OS Keyring, while NEVER deleting `.daynote/sync-state.json`.
        if let Some(aid) = account_id {
            if let Ok(Some(rt)) = load_refresh_token(&aid, &self.config_dir) {
                logout_session(&self.http, &origin, &rt).await;
            }
            delete_refresh_token(&aid, &self.config_dir);
        }

        self.emit_changed(app);
        Ok(self.snapshot(app))
    }

    /// Pauses sync scheduling and validates that `target_dir` does not belong to another account.
    pub fn prepare_directory_switch(&self, target_dir: &Path) -> Result<(), String> {
        let account_id = {
            let mut guard = self.inner.lock().map_err(|e| e.to_string())?;
            guard.paused_for_dir_switch = true;
            if let Some(tx) = guard.sse_stop_tx.take() {
                let _ = tx.send(());
            }
            guard.config.account_id.clone()
        };

        if let Err(err) = validate_target_directory_account(target_dir, account_id.as_deref()) {
            if let Ok(mut guard) = self.inner.lock() {
                guard.paused_for_dir_switch = false;
            }
            return Err(err);
        }
        Ok(())
    }

    pub fn finish_directory_switch(&self, app: &AppHandle, succeeded: bool) {
        {
            if let Ok(mut guard) = self.inner.lock() {
                guard.paused_for_dir_switch = false;
                if succeeded {
                    guard.conflicts.clear();
                }
            }
        }
        self.emit_changed(app);
        if succeeded && self.should_auto_sync() {
            self.ensure_sse_running(app.clone());
            self.sync_trigger.notify_one();
        }
    }

    async fn ensure_valid_access_token(&self) -> Result<(String, String, String, String), String> {
        let read_cached = || -> Result<(String, String, String, Option<String>), String> {
            let guard = self.inner.lock().map_err(|e| e.to_string())?;
            let Some(account_id) = guard.config.account_id.clone() else {
                return Err("尚未登录 DayNote 账号".to_string());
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

        let refresh_token = load_refresh_token(&account_id, &self.config_dir)?
            .ok_or_else(|| "登录凭据已失效，请重新登录".to_string())?;

        let refreshed = refresh_session(&self.http, &origin, &refresh_token).await?;
        save_refresh_token(&account_id, &self.config_dir, &refreshed.refresh_token)?;

        let expires_at =
            Instant::now() + Duration::from_secs(refreshed.expires_in.max(60) as u64);
        if let Ok(mut guard) = self.inner.lock() {
            guard.access_token = Some(refreshed.access_token.clone());
            guard.access_expires_at = Some(expires_at);
        }
        Ok((origin, account_id, device_id, refreshed.access_token))
    }

    pub async fn sync_now(&self, app: &AppHandle) -> Result<SyncSnapshot, String> {
        self.sync_now_internal(app).await?;
        Ok(self.snapshot(app))
    }

    async fn run_sync_attempt(&self, app: &AppHandle) -> Result<engine::SyncCycleOutcome, String> {
        let (origin, account_id, device_id, access_token) =
            self.ensure_valid_access_token().await?;

        // Refresh user & subscription summary so expired state is accurately reflected
        let me = fetch_me(&self.http, &origin, &access_token).await?;
        let writable = me.subscription.as_ref().is_some_and(|s| s.writable);
        let deletion_pending = me.deletion_scheduled_at.clone();
        if let Ok(mut guard) = self.inner.lock() {
            guard.mcp_enabled = me.mcp_enabled;
            guard.subscription = me.subscription.clone();
            guard.config.email = Some(me.email.clone());
            guard.config.display_name = me.display_name.clone();
            guard.avatar_url = me.avatar_url.clone();
            guard.created_at = me.created_at.clone();
            if guard.config.deletion_scheduled_at != deletion_pending {
                guard.config.deletion_scheduled_at = deletion_pending.clone();
                let _ = guard.config.save(&self.config_dir);
            }
        }

        // `/v1/me` 在冷静期仍放行（allowPendingDeletion），因此可以在发出任何
        // 同步请求之前就识别冷静期并直接返回，避免后台拿 403 死循环刷接口。
        if deletion_pending.is_some() {
            return Err(deletion_pending_error(deletion_pending.as_deref()));
        }

        run_sync_cycle(
            app,
            &self.http,
            &origin,
            &access_token,
            &account_id,
            &device_id,
            writable,
        )
        .await
    }

    async fn sync_now_internal(&self, app: &AppHandle) -> Result<(), String> {
        {
            let mut guard = self.inner.lock().map_err(|e| e.to_string())?;
            if guard.config.account_id.is_none() || guard.paused_for_dir_switch {
                return Ok(());
            }
            if guard.sync_in_flight {
                return Ok(());
            }
            guard.sync_in_flight = true;
            guard.status = SyncStatusKind::Syncing;
            guard.last_error = None;
        }
        self.emit_changed(app);

        let mut result = self.run_sync_attempt(app).await;
        if let Err(ref err) = result {
            // 会话已被吊销时重试没有意义：必须立刻清理本地会话，不能继续拿
            // 被踢掉的 refresh token 反复重试。
            if err.starts_with("HTTP_401:")
                && errors::classify_error_message(err) != Some(CloudGuard::SessionRevoked)
            {
                if let Ok(mut guard) = self.inner.lock() {
                    guard.access_token = None;
                    guard.access_expires_at = None;
                }
                result = self.run_sync_attempt(app).await;
            }
        }

        let err_to_return = {
            let mut guard = self.inner.lock().map_err(|e| e.to_string())?;
            guard.sync_in_flight = false;
            match result {
                Ok(outcome) => {
                    guard.quota = Some(outcome.quota);
                    if !outcome.new_conflicts.is_empty() {
                        guard.conflicts.extend(outcome.new_conflicts);
                    }
                    guard.last_synced_at = Some(chrono::Utc::now().to_rfc3339());
                    guard.last_error = None;
                    guard.status = if outcome.writable_blocked {
                        SyncStatusKind::ExpiredReadonly
                    } else if !guard.config.sync_enabled {
                        SyncStatusKind::Paused
                    } else {
                        SyncStatusKind::Synced
                    };
                    None
                }
                Err(err) => {
                    if err.starts_with("HTTP_401:") {
                        guard.access_token = None;
                        guard.access_expires_at = None;
                    }
                    // 守卫错误不能被当成普通网络错误：必须落到专用状态，
                    // 并停止后台同步循环（`should_auto_sync` 会读取这些标记）。
                    match errors::classify_error_message(&err) {
                        Some(CloudGuard::DeletionPending { scheduled_at }) => {
                            if guard.config.deletion_scheduled_at != scheduled_at {
                                guard.config.deletion_scheduled_at = scheduled_at.clone();
                                let _ = guard.config.save(&self.config_dir);
                            }
                            guard.status = SyncStatusKind::DeletionPending;
                            guard.last_error = Some(DELETION_PENDING_MESSAGE.to_string());
                        }
                        Some(CloudGuard::SessionRevoked) => {
                            // 会话已被吊销：立刻清理本地会话并提示重新登录，
                            // 同时删除 Keyring 中被吊销的 refresh token，避免反复重试。
                            let revoked_account_id =
                                clear_local_session(&mut guard, &self.config_dir);
                            if let Some(aid) = revoked_account_id {
                                delete_refresh_token(&aid, &self.config_dir);
                            }
                            guard.last_error = Some(SESSION_REVOKED_MESSAGE.to_string());
                        }
                        None => {
                            guard.last_error = Some(err.clone());
                            guard.status = SyncStatusKind::Error;
                        }
                    }
                    Some(err)
                }
            }
        };

        // Emit OUTSIDE self.inner mutex lock to avoid non-reentrant deadlock via snapshot().
        self.emit_changed(app);
        if let Some(err) = err_to_return {
            return Err(err);
        }
        Ok(())
    }

    fn ensure_sse_running(&self, app: AppHandle) {
        let stop_rx = {
            let Ok(mut guard) = self.inner.lock() else {
                return;
            };
            if guard.sse_stop_tx.is_some()
                || guard.config.account_id.is_none()
                || !guard.config.sync_enabled
                || guard.paused_for_dir_switch
                || guard.config.deletion_scheduled_at.is_some()
            {
                return;
            }
            let (tx, rx) = oneshot::channel();
            guard.sse_stop_tx = Some(tx);
            rx
        };

        let trigger = Arc::clone(&self.sync_trigger);
        let inner = Arc::clone(&self.inner);

        tauri::async_runtime::spawn(async move {
            let mut stop_rx = stop_rx;
            let sse_client = reqwest::Client::builder()
                .build()
                .unwrap_or_else(|_| reqwest::Client::new());

            loop {
                if stop_rx.try_recv().is_ok() {
                    break;
                }
                let mgr = app.state::<SyncManager>();
                if !mgr.should_auto_sync() {
                    break;
                }

                let Ok((origin, _, _, access_token)) = mgr.ensure_valid_access_token().await else {
                    tokio::select! {
                        _ = &mut stop_rx => break,
                        _ = tokio::time::sleep(Duration::from_secs(15)) => continue,
                    }
                };

                let url = format!("{}/v1/sync/events", origin.trim_end_matches('/'));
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
                                    if state.config.deletion_scheduled_at != scheduled_at {
                                        state.config.deletion_scheduled_at = scheduled_at;
                                        let _ = state.config.save(&mgr.config_dir);
                                    }
                                    state.status = SyncStatusKind::DeletionPending;
                                    state.last_error = Some(DELETION_PENDING_MESSAGE.to_string());
                                }
                                CloudGuard::SessionRevoked => {
                                    let revoked_account_id =
                                        clear_local_session(&mut state, &mgr.config_dir);
                                    if let Some(aid) = revoked_account_id {
                                        delete_refresh_token(&aid, &mgr.config_dir);
                                    }
                                    state.last_error = Some(SESSION_REVOKED_MESSAGE.to_string());
                                }
                            }
                        }
                        mgr.emit_changed(&app);
                        break;
                    }
                    tokio::select! {
                        _ = &mut stop_rx => break,
                        _ = tokio::time::sleep(Duration::from_secs(15)) => continue,
                    }
                }

                let mut stream = resp.bytes_stream();
                let mut buffer = String::new();
                loop {
                    let next_chunk = tokio::select! {
                        _ = &mut stop_rx => break,
                        chunk = stream.next() => chunk,
                    };
                    let Some(Ok(bytes)) = next_chunk else {
                        break;
                    };
                    buffer.push_str(&String::from_utf8_lossy(&bytes));
                    while let Some(pos) = buffer.find('\n') {
                        let line = buffer[..pos].trim().to_string();
                        buffer.drain(..=pos);
                        if let Some(json_str) = line.strip_prefix("data:") {
                            if let Ok(val) = serde_json::from_str::<serde_json::Value>(json_str.trim()) {
                                if let Some(remote_cursor) = val.get("cursor").and_then(|v| v.as_i64()) {
                                    let local_cursor = current_notes_dir(&app)
                                        .and_then(|d| SyncStateFile::load(&d).ok().flatten())
                                        .map(|s| s.last_cursor)
                                        .unwrap_or(0);
                                    if remote_cursor > local_cursor {
                                        trigger.notify_one();
                                    }
                                }
                            }
                        }
                    }
                }

                tokio::select! {
                    _ = &mut stop_rx => break,
                    _ = tokio::time::sleep(Duration::from_secs(5)) => {}
                }
            }

            if let Ok(mut guard) = inner.lock() {
                guard.sse_stop_tx = None;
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
            .map_err(|e| format!("获取 MCP 配置失败: {e}"))?;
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
                    gemini: format!("{}/mcp/gemini", origin.trim_end_matches('/')),
                },
            });
        }
        let parsed: McpOverviewResponse = resp
            .json()
            .await
            .map_err(|e| format!("解析 MCP 配置失败: {e}"))?;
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
            .map_err(|e| format!("更新 MCP 开关失败: {e}"))?;
        if !resp.status().is_success() {
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            return Err(format!("更新 MCP 开关失败 ({status}): {text}"));
        }
        if let Ok(mut guard) = self.inner.lock() {
            guard.mcp_enabled = enabled;
        }
        self.emit_changed(app);
        Ok(self.snapshot(app))
    }
}

fn current_notes_dir(app: &AppHandle) -> Option<PathBuf> {
    let state = app.try_state::<AppState>()?;
    let store = state.store.lock().ok()?;
    Some(store.notes_dir().to_path_buf())
}

/// 清理本地会话状态（内存 + 落盘配置），返回被清理的 `account_id`。
///
/// 用于主动退出登录与会话被吊销（`SESSION_REVOKED`）两条路径。
/// 绝不删除 `.daynote/sync-state.json`，以便重新登录后无缝恢复增量同步。
/// 调用方负责删除 Keyring 中的 refresh token，并按需设置 `last_error`。
fn clear_local_session(guard: &mut RuntimeState, config_dir: &Path) -> Option<String> {
    if let Some(tx) = guard.sse_stop_tx.take() {
        let _ = tx.send(());
    }
    if let Some(tx) = guard.login_cancel_tx.take() {
        let _ = tx.send(());
    }

    let account_id = guard.config.account_id.take();
    guard.config.email = None;
    guard.config.display_name = None;
    guard.config.device_id = None;
    guard.config.deletion_scheduled_at = None;
    let _ = guard.config.save(config_dir);

    guard.access_token = None;
    guard.access_expires_at = None;
    guard.subscription = None;
    guard.quota = None;
    guard.mcp_enabled = false;
    guard.avatar_url = None;
    guard.created_at = None;
    guard.last_synced_at = None;
    guard.conflicts.clear();
    guard.status = SyncStatusKind::LoggedOut;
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

#[cfg(test)]
mod tests {
    use super::*;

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
}
