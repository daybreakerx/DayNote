use std::sync::Mutex;
use std::time::Instant;

use tauri::{AppHandle, Emitter, Manager};

#[cfg(not(any(target_os = "android", target_os = "ios")))]
use tauri_plugin_updater::UpdaterExt;

use super::scheduler::{now_wall_secs, AutoCheckScheduler};
#[cfg(not(any(target_os = "android", target_os = "ios")))]
use super::types::{
    is_network_error, is_version_skipped, localize_updater_error, resolve_updater_endpoints,
    should_auto_popup_for_version, DownloadedUpdate, CHECK_TIMEOUT_SECS, DOWNLOAD_TIMEOUT_SECS,
    PROGRESS_EMIT_STEP_BYTES, UPDATER_WINDOW_LABEL,
};
use super::types::{
    status_has_badge_update, status_is_ready_to_install, CheckTrigger, UpdateStatusPayload,
    UPDATER_STATE_EVENT,
};
#[cfg(not(any(target_os = "android", target_os = "ios")))]
use super::window::open_updater_window;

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
        // to the returned Update instance), select endpoints for the active release channel,
        // and enforce the 30s check cap via tokio::time::timeout.
        let receive_beta = app
            .try_state::<crate::settings::SettingsManager>()
            .is_some_and(|manager| manager.receive_beta_updates());
        let endpoints = resolve_updater_endpoints(receive_beta);
        let app_for_before_exit = app.clone();
        let updater_build = app
            .updater_builder()
            .endpoints(endpoints)
            .and_then(|builder| {
                builder
                    .timeout(std::time::Duration::from_secs(DOWNLOAD_TIMEOUT_SECS))
                    .on_before_exit(move || {
                        crate::tray::remove_tray_icon(&app_for_before_exit);
                    })
                    .build()
            });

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
