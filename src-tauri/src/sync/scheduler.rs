use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tauri::{AppHandle, Manager};

use crate::commands::AppState;

use super::auth::{fetch_feature_flags, fetch_me};
use super::avatar_cache;
use super::engine::{
    self, run_sync_cycle, validate_target_directory_account, SyncWarningItem, SyncWarningSource,
    DIRECTORY_SWITCH_ABORTED_ERR,
};
use super::errors::{self, CloudGuard};
use super::keyring_store::delete_refresh_token;
use super::session::{deletion_pending_error, mark_session_auth_expired};
use super::sse::stop_sse_locked;
use super::state::PersistedAccountConfig;
use super::telemetry;
use super::types::{
    is_reauth_required, RuntimeState, SyncSnapshot, SyncStatusKind, DELETION_PENDING_MESSAGE,
    EDIT_ACTIVE_GUARD_SECS, ERROR_RETRY_BACKOFF_SECS, LOCAL_DEBOUNCE_SECS, LOCAL_MAX_WAIT_SECS,
    ME_FLAGS_CACHE_TTL, POLL_INTERVAL_SSE_FALLBACK_SECS, POLL_INTERVAL_SSE_HEALTHY_SECS,
    SESSION_REVOKED_MESSAGE, URGENT_DEBOUNCE_MS,
};
use super::SyncManager;

impl SyncManager {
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

    pub(super) fn should_auto_sync(&self) -> bool {
        let Ok(guard) = self.inner.lock() else {
            return false;
        };
        should_schedule_sync(&guard.config, guard.status, guard.paused_for_dir_switch)
    }

    /// Circuit breaker for automatic write-side triggers (debounce, maxWait, blur flush).
    /// Suspends automatic writes during unwritable / expired-readonly / deletion-pending states,
    /// while letting subsequent local edits retry after transient errors.
    pub(super) fn should_auto_write(&self) -> bool {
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

    fn note_pending_trigger(&self, trigger: telemetry::SyncTelemetryTrigger) {
        if let Ok(mut guard) = self.inner.lock() {
            guard.pending_trigger = Some(trigger);
        }
    }


    /// Triggers an immediate sync flush (e.g., on window blur / tab switch when dirty).
    /// Coalesces into a single `pending_rerun` if a sync cycle is already in flight.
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

    pub(super) fn refresh_avatar_cache_async(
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

}

pub(super) fn current_notes_dir(app: &AppHandle) -> Option<PathBuf> {
    let state = app.try_state::<AppState>()?;
    let store = state.store.lock().ok()?;
    Some(store.notes_dir().to_path_buf())
}

pub(super) async fn prepare_directory_switch_core<F>(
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
pub(super) fn can_run_manual_sync(config: &PersistedAccountConfig, paused_for_dir_switch: bool) -> bool {
    config.account_id.is_some() && !paused_for_dir_switch
}

/// 根据一次同步周期结果计算最新状态。
pub(super) fn resolve_post_sync_status(sync_enabled: bool, writable_blocked: bool) -> SyncStatusKind {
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
pub(super) fn should_schedule_sync(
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
pub(super) fn should_schedule_auto_write(
    config: &PersistedAccountConfig,
    status: SyncStatusKind,
    paused_for_dir_switch: bool,
    subscription_writable: bool,
) -> bool {
    should_schedule_sync(config, status, paused_for_dir_switch)
        && subscription_writable
        && status != SyncStatusKind::ExpiredReadonly
}

pub(super) fn update_window_dirty_entry(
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

pub(super) fn union_window_dirty(map: &HashMap<String, HashSet<String>>) -> HashSet<String> {
    map.values().flat_map(|set| set.iter().cloned()).collect()
}

pub(super) fn recompute_editing_dirty_locked(guard: &mut RuntimeState) {
    guard.editing_dirty_notes = union_window_dirty(&guard.window_dirty_notes);
}


/// 判断用户最近 5 秒内是否处于活跃编辑态（用于定时轮询跳过 Push）。
pub(super) fn is_edit_active_at(last_local_edit_at: Option<Instant>, now: Instant) -> bool {
    last_local_edit_at.is_some_and(|t| {
        now.saturating_duration_since(t) < Duration::from_secs(EDIT_ACTIVE_GUARD_SECS)
    })
}


/// 计算下一次轮询/自动重试的等待秒数：
/// 普通 `Error` 态在前 4 次连续失败内按 `[5, 15, 30, 60]` 退避并以 `base_poll` 封顶，
/// 超过 4 次后回落到 `base_poll`，避免持续断网时高频空转。
pub(super) fn compute_next_poll_secs(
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


/// Merges cycle warnings into persisted runtime warnings:
/// - Pull warnings are deduplicated by `(note_id, title)` and retained across subsequent
///   empty polls until dismissed by the user, directory switch, or logout.
/// - Push warnings are preserved when `skip_push == true` (typing-period poll) and refreshed
///   on full push cycles so fixed oversized notes clear automatically.
pub(super) fn merge_sync_warnings(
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

