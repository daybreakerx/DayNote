use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use chrono::{DateTime, Utc};
use tauri::{AppHandle, Manager};
use tokio::sync::Notify;
use tokio::task::AbortHandle;

use crate::recovery::PreviousBootSnapshot;
use crate::sync::state::{CloudRegion, PersistedAccountConfig};

use super::classifier::{
    calendar_date_for_edition, resolve_edition_for_context, resolve_telemetry_origin,
    split_into_batches,
};
use super::schema::{
    is_valid_semver, sanitize_os_version, ConsecutiveCrashesBucket, EmptyProps, ErrorDomain,
    ErrorOccurredProps, FrontendTelemetryEvent, PanicObservedProps, TelemetryBatchRequest,
    TelemetryContext, TelemetryErrorCode, TelemetryEvent, TelemetryInstallChannel, TelemetryLocale,
    TelemetryPlatform, UncleanExitDetectedProps, WireTelemetryEvent,
    TELEMETRY_FLUSH_THRESHOLD_EVENTS, TELEMETRY_INITIAL_FLUSH_DELAY_SECS, TELEMETRY_MAX_BUCKETS,
    TELEMETRY_MAX_EVENT_COUNT, TELEMETRY_PERIODIC_FLUSH_SECS, TELEMETRY_POST_TIMEOUT_SECS,
};
use super::storage::{BucketEntry, PersistedTelemetryState, TelemetryInner};

const MAX_FRONTEND_ERRORS_PER_CODE_PER_SESSION: usize = 20;

pub struct TelemetryManager {
    config_dir: PathBuf,
    app_version: String,
    platform: TelemetryPlatform,
    os_version: String,
    install_channel: TelemetryInstallChannel,
    enabled: Arc<AtomicBool>,
    http: reqwest::Client,
    inner: Arc<Mutex<TelemetryInner>>,
    flush_notify: Arc<Notify>,
    active_flush_abort: Arc<Mutex<Option<AbortHandle>>>,
    test_origin_override: Option<String>,
}

impl TelemetryManager {
    pub fn new(config_dir: PathBuf, initial_enabled: bool, app_version: String) -> Self {
        Self::new_with_origin_override(config_dir, initial_enabled, app_version, None)
    }

    pub(super) fn new_with_origin_override(
        config_dir: PathBuf,
        initial_enabled: bool,
        app_version: String,
        test_origin_override: Option<String>,
    ) -> Self {
        let mut persisted = PersistedTelemetryState::load(&config_dir);
        let mut buckets = HashMap::new();
        let mut next_seq = 0u64;

        if initial_enabled {
            for item in std::mem::take(&mut persisted.pending_events) {
                let key = (item.context, item.event);
                let count = item.count.clamp(1, TELEMETRY_MAX_EVENT_COUNT);
                if let Some(existing) = buckets.get_mut(&key) {
                    let entry: &mut BucketEntry = existing;
                    entry.count = entry.count.saturating_add(count).min(TELEMETRY_MAX_EVENT_COUNT);
                } else if buckets.len() < TELEMETRY_MAX_BUCKETS {
                    buckets.insert(
                        key,
                        BucketEntry {
                            count,
                            first_seq: next_seq,
                        },
                    );
                    next_seq = next_seq.wrapping_add(1);
                }
            }
        } else if !persisted.pending_events.is_empty() {
            persisted.pending_events.clear();
            let _ = persisted.save(&config_dir);
        }

        // Independent HTTP client with 5s timeout, NO cookies, NO bearer auth, NO account headers.
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(TELEMETRY_POST_TIMEOUT_SECS))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());

        Self {
            config_dir,
            app_version: if is_valid_semver(&app_version) {
                app_version
            } else {
                "0.0.0".to_string()
            },
            platform: TelemetryPlatform::current(),
            os_version: sanitize_os_version(&crate::platform::os_version_string()),
            install_channel: TelemetryInstallChannel::detect(),
            enabled: Arc::new(AtomicBool::new(initial_enabled)),
            http,
            inner: Arc::new(Mutex::new(TelemetryInner {
                persisted,
                buckets,
                next_seq,
                onboarding_seen: HashSet::new(),
                frontend_error_counts: HashMap::new(),
            })),
            flush_notify: Arc::new(Notify::new()),
            active_flush_abort: Arc::new(Mutex::new(None)),
            test_origin_override,
        }
    }

    pub fn enabled_flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.enabled)
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled.load(Ordering::Acquire)
    }

    fn resolve_origin(&self, edition: CloudRegion) -> Option<String> {
        if let Some(over) = &self.test_origin_override {
            return Some(over.clone());
        }
        resolve_telemetry_origin(edition)
    }

    /// Updates the lock-free `AtomicBool` switch. When disabled:
    /// 1. Immediately sets `AtomicBool` to `false`;
    /// 2. Aborts any in-flight flush task;
    /// 3. Clears in-memory buckets and `pending_events` in `telemetry.json`.
    pub fn set_enabled(&self, enabled: bool) {
        self.enabled.store(enabled, Ordering::Release);
        if !enabled {
            self.abort_in_flight_flush();
            if let Ok(mut guard) = self.inner.lock() {
                guard.buckets.clear();
                guard.persisted.pending_events.clear();
                let _ = guard.persisted.save(&self.config_dir);
            }
        }
    }

    fn abort_in_flight_flush(&self) {
        if let Ok(mut guard) = self.active_flush_abort.lock() {
            if let Some(handle) = guard.take() {
                handle.abort();
            }
        }
    }

    pub fn build_context(
        &self,
        edition: CloudRegion,
        locale: TelemetryLocale,
        is_cloud_logged_in: Option<bool>,
    ) -> Option<TelemetryContext> {
        let origin = self.resolve_origin(edition)?;
        Some(TelemetryContext {
            edition,
            origin,
            app_version: self.app_version.clone(),
            platform: self.platform,
            os_version: self.os_version.clone(),
            install_channel: self.install_channel,
            locale,
            is_cloud_logged_in,
        })
    }

    pub fn build_context_for_app(
        &self,
        app: &AppHandle,
        override_is_logged_in: Option<Option<bool>>,
    ) -> Option<TelemetryContext> {
        let resolved_lang = crate::i18n::current_language();
        let (edition, logged_in) = if let Some(sync) = app.try_state::<crate::sync::SyncManager>() {
            sync.telemetry_region_and_login_state(resolved_lang)
        } else {
            let account = PersistedAccountConfig::load(&self.config_dir);
            (
                resolve_edition_for_context(&account, resolved_lang),
                account.account_id.is_some(),
            )
        };
        let is_cloud_logged_in = match override_is_logged_in {
            Some(explicit) => explicit,
            None => Some(logged_in),
        };
        self.build_context(edition, TelemetryLocale::from(resolved_lang), is_cloud_logged_in)
    }

    pub fn record_with_context(&self, ctx: TelemetryContext, event: TelemetryEvent) {
        if !self.is_enabled() {
            return;
        }
        let partition_len = match self.inner.lock() {
            Ok(mut guard) => guard.insert_bucket(ctx, event, 1),
            Err(_) => return,
        };
        if partition_len >= TELEMETRY_FLUSH_THRESHOLD_EVENTS {
            self.flush_notify.notify_one();
        }
    }

    pub fn record_for_app(&self, app: &AppHandle, event: TelemetryEvent) {
        if !self.is_enabled() {
            return;
        }
        if let Some(ctx) = self.build_context_for_app(app, None) {
            self.record_with_context(ctx, event);
        }
    }

    /// Records a validated frontend telemetry event, enforcing per-session deduplication for
    /// `cloud_onboarding_shown` and per-code session caps for frontend errors.
    pub fn record_frontend_event(
        &self,
        app: &AppHandle,
        frontend_event: FrontendTelemetryEvent,
    ) -> Result<(), String> {
        if !self.is_enabled() {
            return Ok(());
        }
        let event = match frontend_event {
            FrontendTelemetryEvent::CloudOnboardingShown(props) => {
                let is_new = self
                    .inner
                    .lock()
                    .map(|mut guard| guard.onboarding_seen.insert(props.entry))
                    .unwrap_or(false);
                if !is_new {
                    return Ok(());
                }
                TelemetryEvent::CloudOnboardingShown(props)
            }
            FrontendTelemetryEvent::DocumentModeToggled(props) => {
                TelemetryEvent::DocumentModeToggled(props)
            }
            FrontendTelemetryEvent::ErrorOccurred(props) => {
                if props.domain != ErrorDomain::Frontend
                    || !props.error_code.is_allowed_for_frontend()
                {
                    return Err("Only frontend domain errors with allowed codes are accepted".to_string());
                }
                let allowed = self
                    .inner
                    .lock()
                    .map(|mut guard| {
                        let count = guard
                            .frontend_error_counts
                            .entry(props.error_code)
                            .or_insert(0);
                        if *count >= MAX_FRONTEND_ERRORS_PER_CODE_PER_SESSION {
                            false
                        } else {
                            *count += 1;
                            true
                        }
                    })
                    .unwrap_or(false);
                if !allowed {
                    return Ok(());
                }
                TelemetryEvent::ErrorOccurred(props)
            }
        };

        self.record_for_app(app, event);
        Ok(())
    }

    /// Consumes `PreviousBootSnapshot` with at-most-once `boot_id` deduplication persisted
    /// at enqueue time. Emits `unclean_exit_detected` and/or `panic_observed` only when evidence
    /// exists; manual Safe Mode with a clean previous exit emits zero crash events.
    pub fn consume_previous_boot(
        &self,
        prev: &PreviousBootSnapshot,
        ctx: TelemetryContext,
    ) -> bool {
        if !self.is_enabled() {
            return false;
        }
        if !prev.had_unclean_exit && !prev.had_panic {
            return false;
        }
        if prev.boot_id.trim().is_empty() {
            return false;
        }

        let prev_version = (!prev.version.trim().is_empty() && is_valid_semver(prev.version.trim()))
            .then(|| prev.version.trim().to_string());

        let Ok(mut guard) = self.inner.lock() else {
            return false;
        };
        if guard.persisted.last_reported_boot_id.as_deref() == Some(prev.boot_id.as_str()) {
            return false;
        }
        guard.persisted.last_reported_boot_id = Some(prev.boot_id.clone());

        if prev.had_unclean_exit {
            guard.insert_bucket(
                ctx.clone(),
                TelemetryEvent::UncleanExitDetected(UncleanExitDetectedProps {
                    consecutive_crashes: ConsecutiveCrashesBucket::from_count(
                        prev.consecutive_crashes,
                    ),
                    previous_version: prev_version.clone(),
                }),
                1,
            );
        }
        if prev.had_panic {
            guard.insert_bucket(
                ctx,
                TelemetryEvent::PanicObserved(PanicObservedProps {
                    previous_version: prev_version,
                }),
                1,
            );
        }

        guard.persisted.pending_events = guard.export_pending();
        let _ = guard.persisted.save(&self.config_dir);
        true
    }

    /// Marks today's calendar date for `edition` as already active (called on `app_launch` so
    /// the same calendar day does not emit a redundant `daily_heartbeat`).
    pub fn mark_active_today(&self, edition: CloudRegion, now_utc: DateTime<Utc>) {
        if !self.is_enabled() {
            return;
        }
        let today = calendar_date_for_edition(edition, now_utc);
        if let Ok(mut guard) = self.inner.lock() {
            if guard.persisted.last_heartbeat_date(edition) != Some(today.as_str()) {
                guard.persisted.set_last_heartbeat_date(edition, today);
                let _ = guard.persisted.save(&self.config_dir);
            }
        }
    }

    /// Records `daily_heartbeat` at most once per calendar day (in the active edition's timezone:
    /// `Asia/Shanghai` for `cn`, `UTC` for `global`).
    pub fn maybe_record_daily_heartbeat(
        &self,
        ctx: TelemetryContext,
        now_utc: DateTime<Utc>,
    ) -> bool {
        if !self.is_enabled() {
            return false;
        }
        let today = calendar_date_for_edition(ctx.edition, now_utc);
        let Ok(mut guard) = self.inner.lock() else {
            return false;
        };
        if guard.persisted.last_heartbeat_date(ctx.edition) == Some(today.as_str()) {
            return false;
        }
        guard.persisted.set_last_heartbeat_date(ctx.edition, today);
        guard.insert_bucket(ctx, TelemetryEvent::DailyHeartbeat(EmptyProps {}), 1);
        let _ = guard.persisted.save(&self.config_dir);
        true
    }

    /// Drains all in-memory buckets into context-partitioned, dual-cap-split wire batches.
    /// Each partition uses its own pinned `origin` and edition-specific lazy UUID v4 `installId`.
    pub fn drain_batches(&self) -> Vec<(String, TelemetryBatchRequest)> {
        if !self.is_enabled() {
            return Vec::new();
        }
        let Ok(mut guard) = self.inner.lock() else {
            return Vec::new();
        };
        if guard.buckets.is_empty() {
            return Vec::new();
        }

        let drained = std::mem::take(&mut guard.buckets);
        let mut by_context: HashMap<TelemetryContext, Vec<(u64, WireTelemetryEvent)>> =
            HashMap::new();
        for ((ctx, ev), entry) in drained {
            by_context
                .entry(ctx)
                .or_default()
                .push((entry.first_seq, ev.to_wire(entry.count)));
        }

        let mut needs_save = !guard.persisted.pending_events.is_empty();
        guard.persisted.pending_events.clear();

        let mut batches = Vec::new();
        for (ctx, mut items) in by_context {
            items.sort_by_key(|(seq, _)| *seq);
            let wire_events: Vec<WireTelemetryEvent> =
                items.into_iter().map(|(_, ev)| ev).collect();
            let (install_id, generated) = guard.persisted.ensure_install_id(ctx.edition);
            if generated {
                needs_save = true;
            }
            let split = split_into_batches(&ctx, &install_id, wire_events);
            for batch in split {
                batches.push((ctx.origin.clone(), batch));
            }
        }

        if needs_save {
            // Best-effort atomic persistence; write failure keeps in-memory install IDs intact.
            let _ = guard.persisted.save(&self.config_dir);
        }

        batches
    }

    /// Flushes all buffered events asynchronously to their pinned `{origin}/v1/telemetry/events`.
    /// Silently drops failed / 429 / 5xx responses (no retry storms, no UI errors).
    pub async fn flush_now(&self) {
        if !self.is_enabled() {
            return;
        }
        let batches = self.drain_batches();
        if batches.is_empty() {
            return;
        }
        for (origin, batch) in batches {
            if !self.is_enabled() {
                return;
            }
            let url = format!("{}/v1/telemetry/events", origin.trim_end_matches('/'));
            let _ = self
                .http
                .post(&url)
                .timeout(Duration::from_secs(TELEMETRY_POST_TIMEOUT_SECS))
                .json(&batch)
                .send()
                .await;
        }
    }

    /// Bounded async flush used during graceful exit (`tray_quit_app`) and update restart.
    pub async fn flush_before_exit(&self, max_wait: Duration) {
        if !self.is_enabled() {
            return;
        }
        let _ = tokio::time::timeout(max_wait, self.flush_now()).await;
    }

    /// Spawns a bounded one-shot fire-and-forget flush (used by Safe Mode early exit).
    pub fn spawn_fire_and_forget_flush(&self, max_wait: Duration) {
        if !self.is_enabled() {
            return;
        }
        let batches = self.drain_batches();
        if batches.is_empty() {
            return;
        }
        let http = self.http.clone();
        let enabled = Arc::clone(&self.enabled);
        let abort_slot = Arc::clone(&self.active_flush_abort);
        let handle = tauri::async_runtime::spawn(async move {
            let _ = tokio::time::timeout(max_wait, async {
                for (origin, batch) in batches {
                    if !enabled.load(Ordering::Acquire) {
                        return;
                    }
                    let url = format!("{}/v1/telemetry/events", origin.trim_end_matches('/'));
                    let _ = http
                        .post(&url)
                        .timeout(Duration::from_secs(TELEMETRY_POST_TIMEOUT_SECS))
                        .json(&batch)
                        .send()
                        .await;
                }
            })
            .await;
        });
        if let Ok(mut guard) = abort_slot.lock() {
            *guard = Some(handle.inner().abort_handle());
        };
    }

    /// Starts the background flush loop:
    /// 1. Initial flush 15 seconds after startup;
    /// 2. Periodic flush every 30 minutes (with cross-calendar-day `daily_heartbeat`),
    ///    or immediate flush when any partition reaches 30 buffered events.
    pub fn start_background_tasks(&self, app: AppHandle) {
        let notify = Arc::clone(&self.flush_notify);
        let abort_slot = Arc::clone(&self.active_flush_abort);
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(Duration::from_secs(TELEMETRY_INITIAL_FLUSH_DELAY_SECS)).await;
            Self::run_tracked_flush(&app, &abort_slot).await;

            let mut interval =
                tokio::time::interval(Duration::from_secs(TELEMETRY_PERIODIC_FLUSH_SECS));
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            // Consume immediate first tick.
            interval.tick().await;

            loop {
                tokio::select! {
                    _ = interval.tick() => {
                        if let Some(telemetry) = app.try_state::<TelemetryManager>() {
                            if let Some(ctx) = telemetry.build_context_for_app(&app, None) {
                                telemetry.maybe_record_daily_heartbeat(ctx, Utc::now());
                            }
                        }
                        Self::run_tracked_flush(&app, &abort_slot).await;
                    }
                    _ = notify.notified() => {
                        Self::run_tracked_flush(&app, &abort_slot).await;
                    }
                }
            }
        });
    }

    async fn run_tracked_flush(app: &AppHandle, abort_slot: &Arc<Mutex<Option<AbortHandle>>>) {
        let Some(telemetry) = app.try_state::<TelemetryManager>() else {
            return;
        };
        if !telemetry.is_enabled() {
            return;
        }
        let batches = telemetry.drain_batches();
        if batches.is_empty() {
            return;
        }
        let http = telemetry.http.clone();
        let enabled = telemetry.enabled_flag();
        let task = tauri::async_runtime::spawn(async move {
            for (origin, batch) in batches {
                if !enabled.load(Ordering::Acquire) {
                    return;
                }
                let url = format!("{}/v1/telemetry/events", origin.trim_end_matches('/'));
                let _ = http
                    .post(&url)
                    .timeout(Duration::from_secs(TELEMETRY_POST_TIMEOUT_SECS))
                    .json(&batch)
                    .send()
                    .await;
            }
        });
        if let Ok(mut guard) = abort_slot.lock() {
            *guard = Some(task.inner().abort_handle());
        }
        let _ = task.await;
        if let Ok(mut guard) = abort_slot.lock() {
            *guard = None;
        }
    }
}

/// Convenience helper to record a backend telemetry event safely from any module
/// (caller must NOT hold `SyncManager.inner` or `DockManager.inner` mutexes).
pub fn record_event(app: &AppHandle, event: TelemetryEvent) {
    if let Some(telemetry) = app.try_state::<TelemetryManager>() {
        telemetry.record_for_app(app, event);
    }
}

/// Convenience helper to record a sanitized backend error bucket safely.
pub fn record_error(app: &AppHandle, domain: ErrorDomain, error_code: TelemetryErrorCode) {
    record_event(
        app,
        TelemetryEvent::ErrorOccurred(ErrorOccurredProps { domain, error_code }),
    );
}
