pub mod assets;
pub mod auth;
pub mod avatar_cache;
pub mod billing;
pub mod engine;
pub mod errors;
pub mod keyring_store;
pub mod state;
pub mod telemetry;

mod manager_api;
mod scheduler;
mod session;
mod sse;
mod types;
#[cfg(test)]
mod tests;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::Notify;

use self::scheduler::current_notes_dir;
use self::sse::stop_sse_locked;
use self::state::{
    run_directory_preflight, CloudRegion, PersistedAccountConfig, SyncPreflightReport,
};
use self::types::RuntimeState;

#[allow(unused_imports)]
pub use self::types::McpEndpoints;
pub use self::types::{
    McpOverviewResponse, SyncSnapshot, SyncStatusKind, APP_FLUSH_BEFORE_EXIT_EVENT,
    SYNC_CHANGED_EVENT,
};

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


    pub fn is_logged_in(&self) -> bool {
        self.inner
            .lock()
            .map(|g| g.config.account_id.is_some())
            .unwrap_or(false)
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

