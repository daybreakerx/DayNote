use std::sync::Mutex;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

#[cfg(not(any(target_os = "android", target_os = "ios")))]
use tauri::window::Color;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
use tauri::WebviewUrl;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
use tauri_plugin_updater::UpdaterExt;

pub const UPDATER_WINDOW_LABEL: &str = "updater";
pub const UPDATER_STATE_EVENT: &str = "daynote://updater-state";

pub const AUTO_CHECK_INTERVAL_SECS: u64 = 6 * 3600;
#[cfg_attr(debug_assertions, allow(dead_code))]
pub const STARTUP_CHECK_DELAY_SECS: u64 = 6;
#[cfg_attr(debug_assertions, allow(dead_code))]
pub const SCHEDULER_TICK_SECS: u64 = 60;
pub const WAKE_JUMP_THRESHOLD_SECS: u64 = 180;
pub const RETRY_BACKOFF_SECS: [u64; 4] = [120, 300, 900, 1800];

const PROGRESS_EMIT_STEP_BYTES: u64 = 64 * 1024;
const CHECK_TIMEOUT_SECS: u64 = 30;
const DOWNLOAD_TIMEOUT_SECS: u64 = 600;

fn now_wall_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckTrigger {
    Manual,
    #[cfg_attr(debug_assertions, allow(dead_code))]
    Startup,
    Periodic,
    WakeFromSleep,
    NetworkRecovery,
}

impl CheckTrigger {
    pub fn is_auto(self) -> bool {
        !matches!(self, Self::Manual)
    }

    pub fn allows_auto_popup(self) -> bool {
        matches!(
            self,
            Self::Startup | Self::WakeFromSleep | Self::NetworkRecovery
        )
    }
}

pub fn is_network_error(raw: &str) -> bool {
    let lower = raw.to_ascii_lowercase();
    lower.contains("timed out")
        || lower.contains("timeout")
        || lower.contains("dns")
        || lower.contains("failed to lookup")
        || lower.contains("error sending request")
        || lower.contains("connection refused")
        || lower.contains("connection reset")
        || lower.contains("connection closed")
        || lower.contains("network")
        || lower.contains("unreachable")
        || lower.contains("broken pipe")
        || lower.contains("unexpected eof")
        || lower.contains("reqwest")
        || lower.contains("hyper")
        || lower.contains("connect error")
}

pub fn retry_backoff_secs(failure_count: u32) -> u64 {
    if failure_count == 0 {
        return RETRY_BACKOFF_SECS[0];
    }
    let idx = (failure_count.saturating_sub(1) as usize).min(RETRY_BACKOFF_SECS.len() - 1);
    RETRY_BACKOFF_SECS[idx]
}

/// Detects whether the host just resumed from sleep/hibernation during a periodic tick.
/// Comparing wall-clock delta against the 180s jump threshold handles both OS sleep modes
/// where monotonic timers pause and modes where timers catch up after resume.
pub fn detect_wake_from_sleep(wall_delta_secs: i64, _mono_delta_secs: u64) -> bool {
    wall_delta_secs >= WAKE_JUMP_THRESHOLD_SECS as i64
}

pub fn is_version_skipped(version: &str, skipped_version: Option<&str>) -> bool {
    let trimmed = version.trim();
    if trimmed.is_empty() {
        return false;
    }
    skipped_version
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .is_some_and(|skipped| skipped == trimmed)
}

pub fn should_auto_popup_for_version(
    trigger: CheckTrigger,
    version: &str,
    notified_version: Option<&str>,
    skipped_version: Option<&str>,
) -> bool {
    if !trigger.allows_auto_popup() {
        return false;
    }
    let trimmed = version.trim();
    if trimmed.is_empty() {
        return false;
    }
    if is_version_skipped(trimmed, skipped_version) {
        return false;
    }
    let already_notified = notified_version
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .is_some_and(|notified| notified == trimmed);
    !already_notified
}

pub fn status_has_badge_update(
    status: &UpdateStatusPayload,
    skipped_version: Option<&str>,
) -> bool {
    match status {
        UpdateStatusPayload::Available { version, .. } => {
            !is_version_skipped(version, skipped_version)
        }
        UpdateStatusPayload::ReadyToInstall { .. } => true,
        _ => false,
    }
}

pub fn status_is_ready_to_install(status: &UpdateStatusPayload) -> bool {
    matches!(status, UpdateStatusPayload::ReadyToInstall { .. })
}

#[derive(Debug, Clone)]
pub struct AutoCheckScheduler {
    started_at_wall_secs: i64,
    last_tick_wall_secs: i64,
    last_tick_mono_secs: u64,
    last_check_wall_secs: Option<i64>,
    consecutive_network_failures: u32,
    next_retry_at_wall_secs: Option<i64>,
}

impl AutoCheckScheduler {
    pub fn new(now_wall_secs: i64, now_mono_secs: u64) -> Self {
        Self {
            started_at_wall_secs: now_wall_secs,
            last_tick_wall_secs: now_wall_secs,
            last_tick_mono_secs: now_mono_secs,
            last_check_wall_secs: None,
            consecutive_network_failures: 0,
            next_retry_at_wall_secs: None,
        }
    }

    pub fn record_check_outcome(
        &mut self,
        now_wall_secs: i64,
        succeeded: bool,
        is_network_err: bool,
    ) {
        self.last_check_wall_secs = Some(now_wall_secs);
        if succeeded {
            self.consecutive_network_failures = 0;
            self.next_retry_at_wall_secs = None;
        } else if is_network_err {
            self.consecutive_network_failures = self.consecutive_network_failures.saturating_add(1);
            let delay = retry_backoff_secs(self.consecutive_network_failures);
            self.next_retry_at_wall_secs = Some(now_wall_secs.saturating_add(delay as i64));
        } else {
            self.consecutive_network_failures = 0;
            self.next_retry_at_wall_secs = None;
        }
    }

    pub fn evaluate_tick(
        &mut self,
        now_wall_secs: i64,
        now_mono_secs: u64,
        auto_check_enabled: bool,
    ) -> Option<CheckTrigger> {
        let wall_delta = now_wall_secs.saturating_sub(self.last_tick_wall_secs);
        let mono_delta = now_mono_secs.saturating_sub(self.last_tick_mono_secs);
        self.last_tick_wall_secs = now_wall_secs;
        self.last_tick_mono_secs = now_mono_secs;

        if !auto_check_enabled {
            return None;
        }

        // Guard against manual system clock rollback so future checks are never stalled.
        if let Some(last) = self.last_check_wall_secs {
            if now_wall_secs < last {
                self.last_check_wall_secs = Some(now_wall_secs);
                if self.consecutive_network_failures > 0 {
                    let delay = retry_backoff_secs(self.consecutive_network_failures);
                    self.next_retry_at_wall_secs =
                        Some(now_wall_secs.saturating_add(delay as i64));
                }
            }
        } else if now_wall_secs < self.started_at_wall_secs {
            self.started_at_wall_secs = now_wall_secs;
        }

        let woke_from_sleep = detect_wake_from_sleep(wall_delta, mono_delta);
        let reference_wall = self
            .last_check_wall_secs
            .unwrap_or(self.started_at_wall_secs);
        let elapsed_since_last = now_wall_secs.saturating_sub(reference_wall);
        let interval_elapsed = elapsed_since_last >= AUTO_CHECK_INTERVAL_SECS as i64;
        let had_network_failure = self.consecutive_network_failures > 0;

        if woke_from_sleep && (interval_elapsed || had_network_failure) {
            return Some(CheckTrigger::WakeFromSleep);
        }

        if had_network_failure {
            if self
                .next_retry_at_wall_secs
                .is_some_and(|due| now_wall_secs >= due)
            {
                return Some(CheckTrigger::NetworkRecovery);
            }
            return None;
        }

        if interval_elapsed {
            return Some(CheckTrigger::Periodic);
        }

        None
    }
}

fn localize_updater_error(raw: &str) -> String {
    let lower = raw.to_ascii_lowercase();
    if lower.contains("timed out") || lower.contains("timeout") {
        return crate::i18n::pick(
            "更新请求超时，请检查网络连接后重试",
            "Update request timed out. Check your network connection and try again.",
        )
        .to_string();
    }
    if lower.contains("dns")
        || lower.contains("failed to lookup")
        || lower.contains("error sending request")
        || lower.contains("connection refused")
        || lower.contains("connection reset")
    {
        return crate::i18n::pick(
            "无法连接更新服务器，请检查网络或代理设置后重试",
            "Unable to reach the update server. Check your network or proxy settings and try again.",
        )
        .to_string();
    }
    if lower.contains("signature") || lower.contains("pubkey") {
        return crate::i18n::pick(
            "更新包签名校验失败，已中止安装",
            "Update signature verification failed; installation aborted.",
        )
        .to_string();
    }
    if lower.contains("404") || lower.contains("not found") {
        return crate::i18n::pick(
            "未找到可用的更新清单，请稍后重试",
            "Update manifest not found. Please try again later.",
        )
        .to_string();
    }
    raw.to_string()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum UpdateStatusPayload {
    Idle {
        #[serde(rename = "currentVersion")]
        current_version: String,
        #[serde(rename = "lastCheckedAt", skip_serializing_if = "Option::is_none")]
        last_checked_at: Option<String>,
    },
    Checking {
        #[serde(rename = "currentVersion")]
        current_version: String,
        #[serde(rename = "lastCheckedAt", skip_serializing_if = "Option::is_none")]
        last_checked_at: Option<String>,
    },
    UpToDate {
        #[serde(rename = "currentVersion")]
        current_version: String,
        #[serde(rename = "lastCheckedAt", skip_serializing_if = "Option::is_none")]
        last_checked_at: Option<String>,
    },
    StoreManaged {
        #[serde(rename = "currentVersion")]
        current_version: String,
        #[serde(rename = "lastCheckedAt", skip_serializing_if = "Option::is_none")]
        last_checked_at: Option<String>,
    },
    Available {
        #[serde(rename = "currentVersion")]
        current_version: String,
        version: String,
        date: Option<String>,
        body: Option<String>,
        #[serde(rename = "lastCheckedAt", skip_serializing_if = "Option::is_none")]
        last_checked_at: Option<String>,
    },
    Downloading {
        #[serde(rename = "currentVersion")]
        current_version: String,
        version: String,
        downloaded: u64,
        total: Option<u64>,
        #[serde(rename = "lastCheckedAt", skip_serializing_if = "Option::is_none")]
        last_checked_at: Option<String>,
    },
    ReadyToInstall {
        #[serde(rename = "currentVersion")]
        current_version: String,
        version: String,
        date: Option<String>,
        body: Option<String>,
        #[serde(rename = "lastCheckedAt", skip_serializing_if = "Option::is_none")]
        last_checked_at: Option<String>,
    },
    Installing {
        #[serde(rename = "currentVersion")]
        current_version: String,
        version: String,
        #[serde(rename = "lastCheckedAt", skip_serializing_if = "Option::is_none")]
        last_checked_at: Option<String>,
    },
    Error {
        #[serde(rename = "currentVersion")]
        current_version: String,
        message: String,
        #[serde(rename = "canRetryDownload")]
        can_retry_download: bool,
        #[serde(rename = "lastCheckedAt", skip_serializing_if = "Option::is_none")]
        last_checked_at: Option<String>,
    },
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
struct DownloadedUpdate {
    update: tauri_plugin_updater::Update,
    bytes: Vec<u8>,
    date: Option<String>,
    body: Option<String>,
}

pub struct UpdaterManager {
    status: Mutex<UpdateStatusPayload>,
    last_checked_at: Mutex<Option<String>>,
    scheduler: Mutex<AutoCheckScheduler>,
    #[cfg_attr(debug_assertions, allow(dead_code))]
    started_at_mono: Instant,
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    pending_update: tauri::async_runtime::Mutex<Option<tauri_plugin_updater::Update>>,
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    downloaded_update: tauri::async_runtime::Mutex<Option<DownloadedUpdate>>,
}

impl UpdaterManager {
    pub fn new(app: &AppHandle) -> Self {
        let current_version = Self::current_version(app);
        let initial_status = if crate::platform::is_packaged_msix() {
            UpdateStatusPayload::StoreManaged {
                current_version,
                last_checked_at: None,
            }
        } else {
            UpdateStatusPayload::Idle {
                current_version,
                last_checked_at: None,
            }
        };
        Self {
            status: Mutex::new(initial_status),
            last_checked_at: Mutex::new(None),
            scheduler: Mutex::new(AutoCheckScheduler::new(now_wall_secs(), 0)),
            started_at_mono: Instant::now(),
            #[cfg(not(any(target_os = "android", target_os = "ios")))]
            pending_update: tauri::async_runtime::Mutex::new(None),
            #[cfg(not(any(target_os = "android", target_os = "ios")))]
            downloaded_update: tauri::async_runtime::Mutex::new(None),
        }
    }

    fn current_version(app: &AppHandle) -> String {
        app.package_info().version.to_string()
    }

    fn last_checked_at(&self) -> Option<String> {
        self.last_checked_at
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    fn set_last_checked_now(&self) -> String {
        let now = chrono::Utc::now().to_rfc3339();
        let mut guard = self
            .last_checked_at
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *guard = Some(now.clone());
        now
    }

    fn record_scheduler_outcome(&self, succeeded: bool, is_network_err: bool) {
        let mut scheduler = self
            .scheduler
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        scheduler.record_check_outcome(now_wall_secs(), succeeded, is_network_err);
    }

    #[cfg_attr(debug_assertions, allow(dead_code))]
    pub fn poll_scheduler_tick(&self, auto_check_enabled: bool) -> Option<CheckTrigger> {
        let mut scheduler = self
            .scheduler
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        scheduler.evaluate_tick(
            now_wall_secs(),
            self.started_at_mono.elapsed().as_secs(),
            auto_check_enabled,
        )
    }

    fn set_and_emit(&self, app: &AppHandle, next: UpdateStatusPayload) {
        let skipped = app
            .try_state::<crate::settings::SettingsManager>()
            .and_then(|manager| manager.skipped_update_version());
        let tray_changed = {
            let mut status = self
                .status
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let was_badge = status_has_badge_update(&status, skipped.as_deref());
            let was_ready = status_is_ready_to_install(&status);
            let is_badge = status_has_badge_update(&next, skipped.as_deref());
            let is_ready = status_is_ready_to_install(&next);
            *status = next.clone();
            was_badge != is_badge || was_ready != is_ready
        };
        let _ = app.emit(UPDATER_STATE_EVENT, &next);
        if tray_changed {
            crate::tray::emit_tray_refresh(app);
        }
    }

    pub fn get_status(&self) -> UpdateStatusPayload {
        self.status
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    pub fn has_available_update(&self, app: &AppHandle) -> bool {
        let skipped = app
            .try_state::<crate::settings::SettingsManager>()
            .and_then(|manager| manager.skipped_update_version());
        status_has_badge_update(&self.get_status(), skipped.as_deref())
    }

    pub fn has_ready_update(&self) -> bool {
        status_is_ready_to_install(&self.get_status())
    }
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
impl UpdaterManager {
    fn maybe_popup_for_version(&self, app: &AppHandle, trigger: CheckTrigger, version: &str) {
        let Some(settings) = app.try_state::<crate::settings::SettingsManager>() else {
            return;
        };
        let notified = settings.notified_update_version();
        let skipped = settings.skipped_update_version();
        if !should_auto_popup_for_version(
            trigger,
            version,
            notified.as_deref(),
            skipped.as_deref(),
        ) {
            return;
        }
        let _ = settings.record_notified_update_version(app, version);
        let window_app = app.clone();
        tauri::async_runtime::spawn_blocking(move || {
            let _ = open_updater_window(&window_app);
        });
    }

    pub async fn check_for_updates(
        &self,
        app: &AppHandle,
        trigger: CheckTrigger,
    ) -> UpdateStatusPayload {
        let current_version = Self::current_version(app);
        if crate::platform::is_packaged_msix() {
            let payload = UpdateStatusPayload::StoreManaged {
                current_version,
                last_checked_at: self.last_checked_at(),
            };
            self.set_and_emit(app, payload.clone());
            return payload;
        }

        let previous_status = {
            let mut status = self
                .status
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if matches!(
                *status,
                UpdateStatusPayload::Checking { .. }
                    | UpdateStatusPayload::Downloading { .. }
                    | UpdateStatusPayload::Installing { .. }
            ) {
                return status.clone();
            }
            if trigger.is_auto() && matches!(*status, UpdateStatusPayload::ReadyToInstall { .. }) {
                return status.clone();
            }
            let prev = status.clone();
            let next = UpdateStatusPayload::Checking {
                current_version: current_version.clone(),
                last_checked_at: self.last_checked_at(),
            };
            *status = next.clone();
            let _ = app.emit(UPDATER_STATE_EVENT, &next);
            prev
        };

        // Pass long download timeout to updater_builder (tauri-plugin-updater binds this timeout
        // to the returned Update instance), and enforce the 30s check cap via tokio::time::timeout.
        let app_for_before_exit = app.clone();
        let updater_build = app
            .updater_builder()
            .timeout(std::time::Duration::from_secs(DOWNLOAD_TIMEOUT_SECS))
            .on_before_exit(move || {
                crate::tray::remove_tray_icon(&app_for_before_exit);
            })
            .build();

        let check_result: Result<Option<tauri_plugin_updater::Update>, (String, String)> =
            match updater_build {
                Ok(updater) => {
                    match tokio::time::timeout(
                        std::time::Duration::from_secs(CHECK_TIMEOUT_SECS),
                        updater.check(),
                    )
                    .await
                    {
                        Ok(Ok(opt)) => Ok(opt),
                        Ok(Err(error)) => {
                            let raw = error.to_string();
                            let localized = localize_updater_error(&raw);
                            Err((raw, localized))
                        }
                        Err(_) => {
                            let raw = "timeout".to_string();
                            let localized = crate::i18n::pick(
                                "检查更新超时，请检查网络连接后重试",
                                "Update check timed out. Check your network connection and try again.",
                            )
                            .to_string();
                            Err((raw, localized))
                        }
                    }
                }
                Err(error) => {
                    let raw = error.to_string();
                    let localized = localize_updater_error(&raw);
                    Err((raw, localized))
                }
            };

        match check_result {
            Ok(Some(update)) => {
                let checked_at = self.set_last_checked_now();
                self.record_scheduler_outcome(true, false);

                let version = update.version.clone();
                let date = update.date.map(|d| d.to_string());
                let body = update.body.clone();

                // If this exact version was already downloaded and ready, preserve ReadyToInstall.
                {
                    let ready_guard = self.downloaded_update.lock().await;
                    if let Some(ready) = ready_guard.as_ref() {
                        if ready.update.version == version {
                            let payload = UpdateStatusPayload::ReadyToInstall {
                                current_version,
                                version: ready.update.version.clone(),
                                date: ready.date.clone(),
                                body: ready.body.clone(),
                                last_checked_at: Some(checked_at),
                            };
                            drop(ready_guard);
                            self.set_and_emit(app, payload.clone());
                            if trigger.is_auto() {
                                self.maybe_popup_for_version(app, trigger, &version);
                            }
                            return payload;
                        }
                    }
                }

                *self.downloaded_update.lock().await = None;
                *self.pending_update.lock().await = Some(update);

                let payload = UpdateStatusPayload::Available {
                    current_version,
                    version: version.clone(),
                    date,
                    body,
                    last_checked_at: Some(checked_at),
                };
                self.set_and_emit(app, payload.clone());

                if trigger.is_auto() {
                    let (skipped, auto_download) = app
                        .try_state::<crate::settings::SettingsManager>()
                        .map(|m| (m.skipped_update_version(), m.auto_download_updates()))
                        .unwrap_or((None, false));

                    let is_skipped = is_version_skipped(&version, skipped.as_deref());
                    if !is_skipped && auto_download {
                        let bg_app = app.clone();
                        tauri::async_runtime::spawn(async move {
                            let manager = bg_app.state::<UpdaterManager>();
                            let _ = manager
                                .download_available_update_inner(&bg_app, true, Some(trigger))
                                .await;
                        });
                    } else {
                        self.maybe_popup_for_version(app, trigger, &version);
                    }
                }

                payload
            }
            Ok(None) => {
                let checked_at = self.set_last_checked_now();
                self.record_scheduler_outcome(true, false);
                *self.pending_update.lock().await = None;
                *self.downloaded_update.lock().await = None;
                let payload = UpdateStatusPayload::UpToDate {
                    current_version,
                    last_checked_at: Some(checked_at),
                };
                self.set_and_emit(app, payload.clone());
                payload
            }
            Err((raw_error, message)) => {
                let is_net_err = is_network_error(&raw_error);
                self.record_scheduler_outcome(false, is_net_err);
                crate::telemetry::record_error(
                    app,
                    crate::telemetry::ErrorDomain::Updater,
                    crate::telemetry::classify_updater_error_code("check", &raw_error),
                );

                if trigger.is_auto() {
                    // Silent background check failures restore previous status without disturbing
                    // existing Available/UpToDate/Idle state; scheduler enters retry backoff.
                    self.set_and_emit(app, previous_status.clone());
                    return previous_status;
                }

                *self.pending_update.lock().await = None;
                *self.downloaded_update.lock().await = None;
                let payload = UpdateStatusPayload::Error {
                    current_version,
                    message,
                    can_retry_download: false,
                    last_checked_at: self.last_checked_at(),
                };
                self.set_and_emit(app, payload.clone());
                payload
            }
        }
    }

    pub async fn download_available_update(&self, app: &AppHandle) -> Result<(), String> {
        self.download_available_update_inner(app, false, None).await
    }

    async fn download_available_update_inner(
        &self,
        app: &AppHandle,
        silent_background: bool,
        popup_trigger_on_ready: Option<CheckTrigger>,
    ) -> Result<(), String> {
        let current_version = Self::current_version(app);
        let last_checked_at = self.last_checked_at();
        if crate::platform::is_packaged_msix() {
            let payload = UpdateStatusPayload::StoreManaged {
                current_version,
                last_checked_at,
            };
            self.set_and_emit(app, payload);
            return Err(crate::i18n::pick(
                "当前版本由 Microsoft Store 管理更新",
                "Updates for this edition are managed by Microsoft Store",
            )
            .to_string());
        }

        {
            let status = self
                .status
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if matches!(
                *status,
                UpdateStatusPayload::Downloading { .. }
                    | UpdateStatusPayload::ReadyToInstall { .. }
                    | UpdateStatusPayload::Installing { .. }
            ) {
                return Ok(());
            }
        }

        let update = self.pending_update.lock().await.take();
        let Some(update) = update else {
            // Already downloaded? Succeed idempotently.
            if self.downloaded_update.lock().await.is_some() {
                return Ok(());
            }
            let message = crate::i18n::pick(
                "当前没有可下载的更新",
                "No update available to download",
            )
            .to_string();
            if !silent_background {
                self.set_and_emit(
                    app,
                    UpdateStatusPayload::Error {
                        current_version,
                        message: message.clone(),
                        can_retry_download: false,
                        last_checked_at,
                    },
                );
            }
            return Err(message);
        };

        let version = update.version.clone();
        let date = update.date.map(|d| d.to_string());
        let body = update.body.clone();

        if !silent_background {
            if let Some(settings) = app.try_state::<crate::settings::SettingsManager>() {
                settings.clear_skipped_update_version_if_matches(app, &version);
            }
        }

        self.set_and_emit(
            app,
            UpdateStatusPayload::Downloading {
                current_version: current_version.clone(),
                version: version.clone(),
                downloaded: 0,
                total: None,
                last_checked_at: last_checked_at.clone(),
            },
        );

        let mut downloaded: u64 = 0;
        let mut last_emitted: Option<u64> = None;

        let bytes = match update
            .download(
                |chunk_len, content_len| {
                    downloaded += chunk_len as u64;
                    let finished = content_len.is_some_and(|total| downloaded >= total);
                    let should_emit = match last_emitted {
                        None => true,
                        Some(previous) => {
                            downloaded.saturating_sub(previous) >= PROGRESS_EMIT_STEP_BYTES
                                || finished
                        }
                    };
                    if should_emit {
                        last_emitted = Some(downloaded);
                        self.set_and_emit(
                            app,
                            UpdateStatusPayload::Downloading {
                                current_version: current_version.clone(),
                                version: version.clone(),
                                downloaded,
                                total: content_len,
                                last_checked_at: last_checked_at.clone(),
                            },
                        );
                    }
                },
                || {},
            )
            .await
        {
            Ok(bytes) => bytes,
            Err(error) => {
                // Preserve Update instance so the user can retry downloading directly without re-checking.
                *self.pending_update.lock().await = Some(update);
                let raw_err = error.to_string();
                crate::telemetry::record_error(
                    app,
                    crate::telemetry::ErrorDomain::Updater,
                    crate::telemetry::classify_updater_error_code("download", &raw_err),
                );
                let message = localize_updater_error(&raw_err);
                if silent_background && app.get_webview_window(UPDATER_WINDOW_LABEL).is_none() {
                    self.set_and_emit(
                        app,
                        UpdateStatusPayload::Available {
                            current_version,
                            version,
                            date,
                            body,
                            last_checked_at,
                        },
                    );
                } else {
                    self.set_and_emit(
                        app,
                        UpdateStatusPayload::Error {
                            current_version,
                            message: message.clone(),
                            can_retry_download: true,
                            last_checked_at,
                        },
                    );
                }
                return Err(message);
            }
        };

        *self.downloaded_update.lock().await = Some(DownloadedUpdate {
            update,
            bytes,
            date: date.clone(),
            body: body.clone(),
        });

        self.set_and_emit(
            app,
            UpdateStatusPayload::ReadyToInstall {
                current_version,
                version: version.clone(),
                date,
                body,
                last_checked_at,
            },
        );

        if let Some(trigger) = popup_trigger_on_ready {
            self.maybe_popup_for_version(app, trigger, &version);
        }

        Ok(())
    }

    pub async fn install_ready_update(&self, app: &AppHandle) -> Result<(), String> {
        let current_version = Self::current_version(app);
        let last_checked_at = self.last_checked_at();
        if crate::platform::is_packaged_msix() {
            let payload = UpdateStatusPayload::StoreManaged {
                current_version,
                last_checked_at,
            };
            self.set_and_emit(app, payload);
            return Err(crate::i18n::pick(
                "当前版本由 Microsoft Store 管理更新",
                "Updates for this edition are managed by Microsoft Store",
            )
            .to_string());
        }

        let ready = self.downloaded_update.lock().await.take();
        let Some(ready) = ready else {
            let message = crate::i18n::pick(
                "当前没有已下载就绪的更新",
                "No downloaded update is ready to install",
            )
            .to_string();
            let has_pending = self.pending_update.lock().await.is_some();
            self.set_and_emit(
                app,
                UpdateStatusPayload::Error {
                    current_version,
                    message: message.clone(),
                    can_retry_download: has_pending,
                    last_checked_at,
                },
            );
            return Err(message);
        };

        let version = ready.update.version.clone();
        self.set_and_emit(
            app,
            UpdateStatusPayload::Installing {
                current_version: current_version.clone(),
                version: version.clone(),
                last_checked_at: last_checked_at.clone(),
            },
        );

        // Flush all dirty buffers and close both sticky note and standalone document windows
        // cleanly before launching the installer.
        let _ = app.emit(crate::sync::APP_FLUSH_BEFORE_EXIT_EVENT, ());
        let flush_app = app.clone();
        let _ = tauri::async_runtime::spawn_blocking(move || {
            let doc_labels =
                crate::document::request_flush_and_close_all_document_windows(&flush_app);
            crate::windows::close_all_note_windows_and_wait(
                &flush_app,
                std::time::Duration::from_millis(5000),
            );
            crate::document::wait_and_force_close_document_windows(
                &flush_app,
                &doc_labels,
                std::time::Duration::from_millis(5000),
            );
        })
        .await;
        let sync_flush = async {
            if let Some(sync) = app.try_state::<crate::sync::SyncManager>() {
                sync.flush_before_exit(app, std::time::Duration::from_secs(3))
                    .await;
            }
        };
        let telemetry_flush = async {
            if let Some(telemetry) = app.try_state::<crate::telemetry::TelemetryManager>() {
                telemetry
                    .flush_before_exit(std::time::Duration::from_millis(800))
                    .await;
            }
        };
        tokio::join!(sync_flush, telemetry_flush);
        crate::tray::remove_tray_icon(app);

        match ready.update.install(ready.bytes) {
            Ok(()) => {
                if let Some(recovery) = app.try_state::<crate::recovery::RecoveryState>() {
                    crate::recovery::mark_clean_exit(
                        recovery.config_dir(),
                        recovery.current_version(),
                    );
                }
                app.restart()
            }
            Err(error) => {
                *self.pending_update.lock().await = Some(ready.update);
                let raw_err = error.to_string();
                crate::telemetry::record_error(
                    app,
                    crate::telemetry::ErrorDomain::Updater,
                    crate::telemetry::classify_updater_error_code("install", &raw_err),
                );
                let message = localize_updater_error(&raw_err);
                self.set_and_emit(
                    app,
                    UpdateStatusPayload::Error {
                        current_version,
                        message: message.clone(),
                        can_retry_download: true,
                        last_checked_at,
                    },
                );
                Err(message)
            }
        }
    }

    /// One-shot compatibility entry point (used by Safe Mode auto-heal): installs immediately
    /// if already downloaded, otherwise downloads then installs.
    pub async fn install_available_update(&self, app: &AppHandle) -> Result<(), String> {
        if self.downloaded_update.lock().await.is_some() {
            return self.install_ready_update(app).await;
        }
        self.download_available_update(app).await?;
        self.install_ready_update(app).await
    }
}

#[cfg(any(target_os = "android", target_os = "ios"))]
impl UpdaterManager {
    pub async fn check_for_updates(
        &self,
        app: &AppHandle,
        _trigger: CheckTrigger,
    ) -> UpdateStatusPayload {
        let current_version = Self::current_version(app);
        let payload = UpdateStatusPayload::Error {
            current_version,
            message: crate::i18n::pick(
                "当前平台不支持应用内更新",
                "In-app updates are not supported on this platform",
            )
            .to_string(),
            can_retry_download: false,
            last_checked_at: self.last_checked_at(),
        };
        self.set_and_emit(app, payload.clone());
        payload
    }

    pub async fn download_available_update(&self, _app: &AppHandle) -> Result<(), String> {
        Err(crate::i18n::pick(
            "当前平台不支持应用内更新",
            "In-app updates are not supported on this platform",
        )
        .to_string())
    }

    pub async fn install_ready_update(&self, _app: &AppHandle) -> Result<(), String> {
        Err(crate::i18n::pick(
            "当前平台不支持应用内更新",
            "In-app updates are not supported on this platform",
        )
        .to_string())
    }

    pub async fn install_available_update(&self, _app: &AppHandle) -> Result<(), String> {
        Err(crate::i18n::pick(
            "当前平台不支持应用内更新",
            "In-app updates are not supported on this platform",
        )
        .to_string())
    }
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub fn open_updater_window(app: &AppHandle) -> Result<(), String> {
    if let Some(window) = app.get_webview_window(UPDATER_WINDOW_LABEL) {
        crate::utility_reveal::focus_existing_utility_window(&window);
        return Ok(());
    }
    crate::utility_reveal::clear_pending(UPDATER_WINDOW_LABEL);

    let win10_frame = crate::platform::uses_css_rounded_frame();
    let pad = if win10_frame {
        crate::platform::WIN10_POPUP_SHADOW_PAD
    } else {
        0.0
    };
    let url = if win10_frame {
        "index.html?view=updater&frame=win10"
    } else {
        "index.html?view=updater"
    };

    let pending_gen = crate::utility_reveal::mark_pending(UPDATER_WINDOW_LABEL);
    let mut builder = crate::windows::webview_window_builder(
        app,
        UPDATER_WINDOW_LABEL,
        WebviewUrl::App(url.into()),
    )
    .title(crate::i18n::updater_window_title(
        crate::i18n::current_language(),
    ))
    .visible(false)
    .inner_size(384.0 + 2.0 * pad, 340.0 + 2.0 * pad)
    .decorations(false)
    .resizable(false)
    .maximizable(false)
    .minimizable(false)
    .always_on_top(true)
    .center();
    builder = if win10_frame {
        builder
            .transparent(true)
            .shadow(false)
            .background_color(Color(0, 0, 0, 0))
    } else {
        builder
            .shadow(true)
            .background_color(Color(0xFC, 0xF6, 0xCE, 0xFF))
    };
    let window = match builder.build() {
        Ok(win) => win,
        Err(error) => {
            crate::utility_reveal::clear_pending(UPDATER_WINDOW_LABEL);
            return Err(error.to_string());
        }
    };

    if !win10_frame {
        crate::platform::apply_rounded_window_corners(&window);
    }
    crate::utility_reveal::attach_and_schedule_fallback(app, &window, pending_gen);
    Ok(())
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub fn close_updater_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(UPDATER_WINDOW_LABEL) {
        let _ = window.close();
    }
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub fn schedule_startup_check(app: AppHandle) {
    if crate::platform::is_packaged_msix() {
        return;
    }
    tauri::async_runtime::spawn(async move {
        #[cfg(not(debug_assertions))]
        {
            tokio::time::sleep(std::time::Duration::from_secs(STARTUP_CHECK_DELAY_SECS)).await;

            let auto_enabled = app
                .try_state::<crate::settings::SettingsManager>()
                .map(|m| m.auto_check_updates())
                .unwrap_or(true);
            if auto_enabled {
                let manager = app.state::<UpdaterManager>();
                let _ = manager.check_for_updates(&app, CheckTrigger::Startup).await;
            }

            let mut interval =
                tokio::time::interval(std::time::Duration::from_secs(SCHEDULER_TICK_SECS));
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            // Consume the immediate first tick.
            interval.tick().await;

            loop {
                interval.tick().await;
                if crate::platform::is_packaged_msix() {
                    break;
                }
                if app
                    .try_state::<crate::sync::SyncManager>()
                    .is_some_and(|sync| sync.is_exiting())
                {
                    break;
                }
                let auto_enabled = app
                    .try_state::<crate::settings::SettingsManager>()
                    .map(|m| m.auto_check_updates())
                    .unwrap_or(true);
                let manager = app.state::<UpdaterManager>();
                if let Some(trigger) = manager.poll_scheduler_tick(auto_enabled) {
                    let _ = manager.check_for_updates(&app, trigger).await;
                }
            }
        }
        #[cfg(debug_assertions)]
        {
            let _ = &app;
        }
    });
}

#[cfg(any(target_os = "android", target_os = "ios"))]
pub fn open_updater_window(_app: &AppHandle) -> Result<(), String> {
    Err(crate::i18n::pick(
        "当前平台不支持应用内更新",
        "In-app updates are not supported on this platform",
    )
    .to_string())
}

#[cfg(any(target_os = "android", target_os = "ios"))]
pub fn close_updater_window(_app: &AppHandle) {}

#[cfg(any(target_os = "android", target_os = "ios"))]
pub fn schedule_startup_check(_app: AppHandle) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serializes_all_status_payloads_with_camel_case_fields() {
        let checked = Some("2026-12-28T06:00:00Z".to_string());

        let available = UpdateStatusPayload::Available {
            current_version: "0.2.3".to_string(),
            version: "0.2.5".to_string(),
            date: Some("2026-12-28T00:00:00Z".to_string()),
            body: Some("release notes".to_string()),
            last_checked_at: checked.clone(),
        };
        assert_eq!(
            serde_json::to_value(&available).expect("serialize available payload"),
            serde_json::json!({
                "status": "available",
                "currentVersion": "0.2.3",
                "version": "0.2.5",
                "date": "2026-12-28T00:00:00Z",
                "body": "release notes",
                "lastCheckedAt": "2026-12-28T06:00:00Z"
            })
        );

        let idle = UpdateStatusPayload::Idle {
            current_version: "0.2.3".to_string(),
            last_checked_at: None,
        };
        assert_eq!(
            serde_json::to_value(&idle).expect("serialize idle payload"),
            serde_json::json!({ "status": "idle", "currentVersion": "0.2.3" })
        );

        let checking = UpdateStatusPayload::Checking {
            current_version: "0.2.3".to_string(),
            last_checked_at: checked.clone(),
        };
        assert_eq!(
            serde_json::to_value(&checking).expect("serialize checking payload"),
            serde_json::json!({
                "status": "checking",
                "currentVersion": "0.2.3",
                "lastCheckedAt": "2026-12-28T06:00:00Z"
            })
        );

        let up_to_date = UpdateStatusPayload::UpToDate {
            current_version: "0.2.3".to_string(),
            last_checked_at: checked.clone(),
        };
        assert_eq!(
            serde_json::to_value(&up_to_date).expect("serialize up-to-date payload"),
            serde_json::json!({
                "status": "upToDate",
                "currentVersion": "0.2.3",
                "lastCheckedAt": "2026-12-28T06:00:00Z"
            })
        );

        let downloading = UpdateStatusPayload::Downloading {
            current_version: "0.2.3".to_string(),
            version: "0.2.5".to_string(),
            downloaded: 1024,
            total: Some(4096),
            last_checked_at: checked.clone(),
        };
        assert_eq!(
            serde_json::to_value(&downloading).expect("serialize downloading payload"),
            serde_json::json!({
                "status": "downloading",
                "currentVersion": "0.2.3",
                "version": "0.2.5",
                "downloaded": 1024,
                "total": 4096,
                "lastCheckedAt": "2026-12-28T06:00:00Z"
            })
        );

        let ready = UpdateStatusPayload::ReadyToInstall {
            current_version: "0.2.3".to_string(),
            version: "0.2.5".to_string(),
            date: Some("2026-12-28T00:00:00Z".to_string()),
            body: Some("ready notes".to_string()),
            last_checked_at: checked.clone(),
        };
        assert_eq!(
            serde_json::to_value(&ready).expect("serialize ready-to-install payload"),
            serde_json::json!({
                "status": "readyToInstall",
                "currentVersion": "0.2.3",
                "version": "0.2.5",
                "date": "2026-12-28T00:00:00Z",
                "body": "ready notes",
                "lastCheckedAt": "2026-12-28T06:00:00Z"
            })
        );

        let installing = UpdateStatusPayload::Installing {
            current_version: "0.2.3".to_string(),
            version: "0.2.5".to_string(),
            last_checked_at: checked.clone(),
        };
        assert_eq!(
            serde_json::to_value(&installing).expect("serialize installing payload"),
            serde_json::json!({
                "status": "installing",
                "currentVersion": "0.2.3",
                "version": "0.2.5",
                "lastCheckedAt": "2026-12-28T06:00:00Z"
            })
        );

        let store_managed = UpdateStatusPayload::StoreManaged {
            current_version: "0.2.3".to_string(),
            last_checked_at: None,
        };
        assert_eq!(
            serde_json::to_value(&store_managed).expect("serialize store-managed payload"),
            serde_json::json!({ "status": "storeManaged", "currentVersion": "0.2.3" })
        );

        let error_retry = UpdateStatusPayload::Error {
            current_version: "0.2.3".to_string(),
            message: "download failed".to_string(),
            can_retry_download: true,
            last_checked_at: checked,
        };
        assert_eq!(
            serde_json::to_value(&error_retry).expect("serialize error payload"),
            serde_json::json!({
                "status": "error",
                "currentVersion": "0.2.3",
                "message": "download failed",
                "canRetryDownload": true,
                "lastCheckedAt": "2026-12-28T06:00:00Z"
            })
        );
    }

    #[test]
    fn periodic_check_triggers_only_after_six_hours_and_never_allows_popup() {
        let base_wall = 1_700_000_000_i64;
        let mut scheduler = AutoCheckScheduler::new(base_wall, 0);
        scheduler.record_check_outcome(base_wall, true, false);

        // Regular 60s ticks before 6h do nothing.
        let mut wall = base_wall;
        let mut mono = 0_u64;
        for _ in 0..359 {
            wall += 60;
            mono += 60;
            assert_eq!(scheduler.evaluate_tick(wall, mono, true), None);
        }

        // At 6h (360 * 60 = 21600s), triggers Periodic which must NOT allow auto popup.
        wall += 60;
        mono += 60;
        let trigger = scheduler.evaluate_tick(wall, mono, true);
        assert_eq!(trigger, Some(CheckTrigger::Periodic));
        assert!(!trigger.unwrap().allows_auto_popup());

        // Disabled auto_check suppresses all triggers.
        assert_eq!(scheduler.evaluate_tick(wall + 60, mono + 60, false), None);
    }

    #[test]
    fn wake_from_sleep_detection_triggers_popup_eligible_check_when_overdue_or_failed() {
        let base_wall = 1_700_000_000_i64;
        let mut scheduler = AutoCheckScheduler::new(base_wall, 0);
        scheduler.record_check_outcome(base_wall, true, false);

        // Short sleep (10 min) while last check succeeded and < 6h elapsed -> no check.
        assert!(!detect_wake_from_sleep(60, 60));
        assert!(detect_wake_from_sleep(180, 60));
        assert_eq!(
            scheduler.evaluate_tick(base_wall + 600, 60, true),
            None
        );

        // Long sleep (7 hours) -> triggers WakeFromSleep which allows auto popup.
        let wake_wall = base_wall + 7 * 3600;
        let trigger = scheduler.evaluate_tick(wake_wall, 120, true);
        assert_eq!(trigger, Some(CheckTrigger::WakeFromSleep));
        assert!(trigger.unwrap().allows_auto_popup());

        // If last check failed with a network error, even a 5-minute sleep triggers WakeFromSleep.
        scheduler.record_check_outcome(wake_wall, false, true);
        let short_wake_trigger = scheduler.evaluate_tick(wake_wall + 300, 180, true);
        assert_eq!(short_wake_trigger, Some(CheckTrigger::WakeFromSleep));
    }

    #[test]
    fn network_failure_backoff_follows_2m_5m_15m_30m_cap_and_allows_recovery_popup() {
        assert_eq!(retry_backoff_secs(1), 120);
        assert_eq!(retry_backoff_secs(2), 300);
        assert_eq!(retry_backoff_secs(3), 900);
        assert_eq!(retry_backoff_secs(4), 1800);
        assert_eq!(retry_backoff_secs(5), 1800);
        assert_eq!(retry_backoff_secs(20), 1800);

        let base_wall = 1_700_000_000_i64;
        let mut scheduler = AutoCheckScheduler::new(base_wall, 0);

        // Failure #1 -> retry after 120s.
        scheduler.record_check_outcome(base_wall, false, true);
        assert_eq!(scheduler.evaluate_tick(base_wall + 60, 60, true), None);
        let t1 = scheduler.evaluate_tick(base_wall + 120, 120, true);
        assert_eq!(t1, Some(CheckTrigger::NetworkRecovery));
        assert!(t1.unwrap().allows_auto_popup());

        // Failure #2 -> retry after 300s (5m) across regular 60s awake ticks.
        let fail2 = base_wall + 120;
        scheduler.record_check_outcome(fail2, false, true);
        let mut wall = fail2;
        let mut mono = 120_u64;
        for _ in 0..4 {
            wall += 60;
            mono += 60;
            assert_eq!(scheduler.evaluate_tick(wall, mono, true), None);
        }
        wall += 60;
        mono += 60;
        assert_eq!(
            scheduler.evaluate_tick(wall, mono, true),
            Some(CheckTrigger::NetworkRecovery)
        );

        // Failure #3 -> retry after 900s (15m) across regular 60s awake ticks.
        let fail3 = wall;
        scheduler.record_check_outcome(fail3, false, true);
        for _ in 0..14 {
            wall += 60;
            mono += 60;
            assert_eq!(scheduler.evaluate_tick(wall, mono, true), None);
        }
        wall += 60;
        mono += 60;
        assert_eq!(
            scheduler.evaluate_tick(wall, mono, true),
            Some(CheckTrigger::NetworkRecovery)
        );

        // Failure #4 -> retry capped at 1800s (30m) across regular 60s awake ticks.
        let fail4 = wall;
        scheduler.record_check_outcome(fail4, false, true);
        for _ in 0..29 {
            wall += 60;
            mono += 60;
            assert_eq!(scheduler.evaluate_tick(wall, mono, true), None);
        }
        wall += 60;
        mono += 60;
        assert_eq!(
            scheduler.evaluate_tick(wall, mono, true),
            Some(CheckTrigger::NetworkRecovery)
        );

        // Once network recovers and check succeeds, backoff resets back to 6h periodic interval.
        scheduler.record_check_outcome(wall, true, false);
        for _ in 0..30 {
            wall += 60;
            mono += 60;
            assert_eq!(scheduler.evaluate_tick(wall, mono, true), None);
        }
    }

    #[test]
    fn popup_dedup_and_skipped_version_policy_rules() {
        // Popup allowed once per version for Startup / WakeFromSleep / NetworkRecovery.
        assert!(should_auto_popup_for_version(
            CheckTrigger::Startup,
            "0.2.5",
            None,
            None
        ));
        assert!(should_auto_popup_for_version(
            CheckTrigger::WakeFromSleep,
            "0.2.5",
            None,
            None
        ));
        assert!(should_auto_popup_for_version(
            CheckTrigger::NetworkRecovery,
            "0.2.5",
            None,
            None
        ));

        // Periodic and Manual never trigger auto popup.
        assert!(!should_auto_popup_for_version(
            CheckTrigger::Periodic,
            "0.2.5",
            None,
            None
        ));
        assert!(!should_auto_popup_for_version(
            CheckTrigger::Manual,
            "0.2.5",
            None,
            None
        ));

        // Same version already notified -> never auto-popup a second time.
        assert!(!should_auto_popup_for_version(
            CheckTrigger::Startup,
            "0.2.5",
            Some("0.2.5"),
            None
        ));
        assert!(!should_auto_popup_for_version(
            CheckTrigger::WakeFromSleep,
            "0.2.5",
            Some("0.2.5"),
            None
        ));

        // Newer version -> allowed to auto-popup once again.
        assert!(should_auto_popup_for_version(
            CheckTrigger::Startup,
            "0.2.6",
            Some("0.2.5"),
            None
        ));

        // Skipped version -> suppresses both auto-popup and badge dot.
        assert!(!should_auto_popup_for_version(
            CheckTrigger::Startup,
            "0.2.5",
            None,
            Some("0.2.5")
        ));
        assert!(should_auto_popup_for_version(
            CheckTrigger::Startup,
            "0.2.6",
            None,
            Some("0.2.5")
        ));

        let avail = UpdateStatusPayload::Available {
            current_version: "0.2.3".to_string(),
            version: "0.2.5".to_string(),
            date: None,
            body: None,
            last_checked_at: None,
        };
        assert!(status_has_badge_update(&avail, None));
        assert!(status_has_badge_update(&avail, Some("0.2.4")));
        assert!(!status_has_badge_update(&avail, Some("0.2.5")));

        let ready = UpdateStatusPayload::ReadyToInstall {
            current_version: "0.2.3".to_string(),
            version: "0.2.5".to_string(),
            date: None,
            body: None,
            last_checked_at: None,
        };
        assert!(status_has_badge_update(&ready, Some("0.2.5")));
        assert!(status_is_ready_to_install(&ready));
    }

    #[test]
    fn localizes_and_classifies_common_updater_errors() {
        assert!(is_network_error("operation timed out"));
        assert!(is_network_error("error sending request for url: dns error"));
        assert!(is_network_error("connection reset by peer"));
        assert!(!is_network_error("invalid signature for pubkey"));

        let timeout_msg = localize_updater_error("operation timed out");
        assert_ne!(timeout_msg, "operation timed out");

        let dns_msg = localize_updater_error("error sending request for url: dns error");
        assert_ne!(dns_msg, "error sending request for url: dns error");

        let sig_msg = localize_updater_error("invalid signature for pubkey");
        assert_ne!(sig_msg, "invalid signature for pubkey");

        let passthrough = localize_updater_error("some custom unexpected error");
        assert_eq!(passthrough, "some custom unexpected error");
    }
}
