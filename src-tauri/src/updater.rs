use std::sync::Mutex;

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

const PROGRESS_EMIT_STEP_BYTES: u64 = 64 * 1024;
const CHECK_TIMEOUT_SECS: u64 = 30;
const DOWNLOAD_TIMEOUT_SECS: u64 = 600;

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

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum UpdateStatusPayload {
    Idle {
        #[serde(rename = "currentVersion")]
        current_version: String,
    },
    Checking {
        #[serde(rename = "currentVersion")]
        current_version: String,
    },
    UpToDate {
        #[serde(rename = "currentVersion")]
        current_version: String,
    },
    StoreManaged {
        #[serde(rename = "currentVersion")]
        current_version: String,
    },
    Available {
        #[serde(rename = "currentVersion")]
        current_version: String,
        version: String,
        date: Option<String>,
        body: Option<String>,
    },
    Downloading {
        #[serde(rename = "currentVersion")]
        current_version: String,
        version: String,
        downloaded: u64,
        total: Option<u64>,
    },
    Installing {
        #[serde(rename = "currentVersion")]
        current_version: String,
        version: String,
    },
    Error {
        #[serde(rename = "currentVersion")]
        current_version: String,
        message: String,
    },
}

pub struct UpdaterManager {
    status: Mutex<UpdateStatusPayload>,
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    pending_update: tauri::async_runtime::Mutex<Option<tauri_plugin_updater::Update>>,
}

impl UpdaterManager {
    pub fn new(app: &AppHandle) -> Self {
        let current_version = Self::current_version(app);
        let initial_status = if crate::platform::is_packaged_msix() {
            UpdateStatusPayload::StoreManaged { current_version }
        } else {
            UpdateStatusPayload::Idle { current_version }
        };
        Self {
            status: Mutex::new(initial_status),
            #[cfg(not(any(target_os = "android", target_os = "ios")))]
            pending_update: tauri::async_runtime::Mutex::new(None),
        }
    }

    fn current_version(app: &AppHandle) -> String {
        app.package_info().version.to_string()
    }

    fn set_and_emit(&self, app: &AppHandle, next: UpdateStatusPayload) {
        let availability_changed = {
            let mut status = self
                .status
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let was_available = matches!(*status, UpdateStatusPayload::Available { .. });
            let is_available = matches!(next, UpdateStatusPayload::Available { .. });
            *status = next.clone();
            was_available != is_available
        };
        let _ = app.emit(UPDATER_STATE_EVENT, &next);
        if availability_changed {
            crate::tray::emit_tray_refresh(app);
        }
    }

    pub fn get_status(&self) -> UpdateStatusPayload {
        self.status
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    pub fn has_available_update(&self) -> bool {
        matches!(self.get_status(), UpdateStatusPayload::Available { .. })
    }
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
impl UpdaterManager {
    pub async fn check_for_updates(
        &self,
        app: &AppHandle,
        open_if_available: bool,
    ) -> UpdateStatusPayload {
        let current_version = Self::current_version(app);
        if crate::platform::is_packaged_msix() {
            let payload = UpdateStatusPayload::StoreManaged { current_version };
            self.set_and_emit(app, payload.clone());
            return payload;
        }
        let checking_payload = {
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
            let next = UpdateStatusPayload::Checking {
                current_version: current_version.clone(),
            };
            *status = next.clone();
            next
        };
        let _ = app.emit(UPDATER_STATE_EVENT, &checking_payload);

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

        let check_result: Result<Option<tauri_plugin_updater::Update>, String> = match updater_build
        {
            Ok(updater) => {
                match tokio::time::timeout(
                    std::time::Duration::from_secs(CHECK_TIMEOUT_SECS),
                    updater.check(),
                )
                .await
                {
                    Ok(Ok(opt)) => Ok(opt),
                    Ok(Err(error)) => Err(localize_updater_error(&error.to_string())),
                    Err(_) => Err(crate::i18n::pick(
                        "检查更新超时，请检查网络连接后重试",
                        "Update check timed out. Check your network connection and try again.",
                    )
                    .to_string()),
                }
            }
            Err(error) => Err(localize_updater_error(&error.to_string())),
        };

        match check_result {
            Ok(Some(update)) => {
                let version = update.version.clone();
                let date = update.date.map(|d| d.to_string());
                let body = update.body.clone();
                *self.pending_update.lock().await = Some(update);

                let payload = UpdateStatusPayload::Available {
                    current_version,
                    version,
                    date,
                    body,
                };
                self.set_and_emit(app, payload.clone());

                if open_if_available {
                    let _ = open_updater_window(app);
                }
                payload
            }
            Ok(None) => {
                *self.pending_update.lock().await = None;
                let payload = UpdateStatusPayload::UpToDate { current_version };
                self.set_and_emit(app, payload.clone());
                payload
            }
            Err(message) => {
                *self.pending_update.lock().await = None;
                let payload = UpdateStatusPayload::Error {
                    current_version,
                    message,
                };
                self.set_and_emit(app, payload.clone());
                payload
            }
        }
    }

    pub async fn install_available_update(&self, app: &AppHandle) -> Result<(), String> {
        let current_version = Self::current_version(app);
        if crate::platform::is_packaged_msix() {
            let payload = UpdateStatusPayload::StoreManaged { current_version };
            self.set_and_emit(app, payload);
            return Err(crate::i18n::pick("当前版本由 Microsoft Store 管理更新", "Updates for this edition are managed by Microsoft Store").to_string());
        }
        let update = self.pending_update.lock().await.take();
        let Some(update) = update else {
            let message = crate::i18n::pick("当前没有可安装的更新", "No update available to install").to_string();
            self.set_and_emit(
                app,
                UpdateStatusPayload::Error {
                    current_version,
                    message: message.clone(),
                },
            );
            return Err(message);
        };

        let version = update.version.clone();

        self.set_and_emit(
            app,
            UpdateStatusPayload::Downloading {
                current_version: current_version.clone(),
                version: version.clone(),
                downloaded: 0,
                total: None,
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
                            },
                        );
                    }
                },
                || {
                    self.set_and_emit(
                        app,
                        UpdateStatusPayload::Installing {
                            current_version: current_version.clone(),
                            version: version.clone(),
                        },
                    );
                },
            )
            .await
        {
            Ok(bytes) => bytes,
            Err(error) => {
                let message = localize_updater_error(&error.to_string());
                self.set_and_emit(
                    app,
                    UpdateStatusPayload::Error {
                        current_version,
                        message: message.clone(),
                    },
                );
                return Err(message);
            }
        };

        // Flush all dirty buffers and close both sticky note and standalone document windows
        // cleanly before launching the installer.
        let _ = app.emit(crate::sync::APP_FLUSH_BEFORE_EXIT_EVENT, ());
        let flush_app = app.clone();
        let _ = tauri::async_runtime::spawn_blocking(move || {
            let doc_labels = crate::document::request_flush_and_close_all_document_windows(&flush_app);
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
        if let Some(sync) = app.try_state::<crate::sync::SyncManager>() {
            sync.flush_before_exit(app, std::time::Duration::from_secs(3))
                .await;
        }
        crate::tray::remove_tray_icon(app);

        match update.install(bytes) {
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
                let message = localize_updater_error(&error.to_string());
                self.set_and_emit(
                    app,
                    UpdateStatusPayload::Error {
                        current_version,
                        message: message.clone(),
                    },
                );
                Err(message)
            }
        }
    }
}

#[cfg(any(target_os = "android", target_os = "ios"))]
impl UpdaterManager {
    pub async fn check_for_updates(
        &self,
        app: &AppHandle,
        _open_if_available: bool,
    ) -> UpdateStatusPayload {
        let current_version = Self::current_version(app);
        let payload = UpdateStatusPayload::Error {
            current_version,
            message: crate::i18n::pick("当前平台不支持应用内更新", "In-app updates are not supported on this platform").to_string(),
        };
        self.set_and_emit(app, payload.clone());
        payload
    }

    pub async fn install_available_update(&self, _app: &AppHandle) -> Result<(), String> {
        Err(crate::i18n::pick("当前平台不支持应用内更新", "In-app updates are not supported on this platform").to_string())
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
    .title(crate::i18n::updater_window_title(crate::i18n::current_language()))
    .visible(false)
    .inner_size(360.0 + 2.0 * pad, 320.0 + 2.0 * pad)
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
            let _ = tauri::async_runtime::spawn_blocking(|| {
                std::thread::sleep(std::time::Duration::from_secs(6));
            })
            .await;
            let manager = app.state::<UpdaterManager>();
            let _ = manager.check_for_updates(&app, true).await;
        }
        #[cfg(debug_assertions)]
        {
            let _ = &app;
        }
    });
}

#[cfg(any(target_os = "android", target_os = "ios"))]
pub fn open_updater_window(_app: &AppHandle) -> Result<(), String> {
    Err(crate::i18n::pick("当前平台不支持应用内更新", "In-app updates are not supported on this platform").to_string())
}

#[cfg(any(target_os = "android", target_os = "ios"))]
pub fn close_updater_window(_app: &AppHandle) {}

#[cfg(any(target_os = "android", target_os = "ios"))]
pub fn schedule_startup_check(_app: AppHandle) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serializes_status_payloads_with_camel_case_fields() {
        let payload = UpdateStatusPayload::Available {
            current_version: "0.1.0".to_string(),
            version: "0.2.0".to_string(),
            date: Some("2026-01-01T00:00:00Z".to_string()),
            body: Some("release notes".to_string()),
        };
        let value = serde_json::to_value(&payload).expect("serialize available payload");
        assert_eq!(
            value,
            serde_json::json!({
                "status": "available",
                "currentVersion": "0.1.0",
                "version": "0.2.0",
                "date": "2026-01-01T00:00:00Z",
                "body": "release notes"
            })
        );

        let idle = UpdateStatusPayload::Idle {
            current_version: "0.1.0".to_string(),
        };
        assert_eq!(
            serde_json::to_value(&idle).expect("serialize idle payload"),
            serde_json::json!({ "status": "idle", "currentVersion": "0.1.0" })
        );

        let checking = UpdateStatusPayload::Checking {
            current_version: "0.1.0".to_string(),
        };
        assert_eq!(
            serde_json::to_value(&checking).expect("serialize checking payload"),
            serde_json::json!({ "status": "checking", "currentVersion": "0.1.0" })
        );

        let up_to_date = UpdateStatusPayload::UpToDate {
            current_version: "0.1.0".to_string(),
        };
        assert_eq!(
            serde_json::to_value(&up_to_date).expect("serialize up-to-date payload"),
            serde_json::json!({ "status": "upToDate", "currentVersion": "0.1.0" })
        );

        let downloading = UpdateStatusPayload::Downloading {
            current_version: "0.1.0".to_string(),
            version: "0.2.0".to_string(),
            downloaded: 1024,
            total: Some(4096),
        };
        assert_eq!(
            serde_json::to_value(&downloading).expect("serialize downloading payload"),
            serde_json::json!({
                "status": "downloading",
                "currentVersion": "0.1.0",
                "version": "0.2.0",
                "downloaded": 1024,
                "total": 4096
            })
        );

        let installing = UpdateStatusPayload::Installing {
            current_version: "0.1.0".to_string(),
            version: "0.2.0".to_string(),
        };
        assert_eq!(
            serde_json::to_value(&installing).expect("serialize installing payload"),
            serde_json::json!({
                "status": "installing",
                "currentVersion": "0.1.0",
                "version": "0.2.0"
            })
        );

        let store_managed = UpdateStatusPayload::StoreManaged {
            current_version: "0.1.0".to_string(),
        };
        assert_eq!(
            serde_json::to_value(&store_managed).expect("serialize store-managed payload"),
            serde_json::json!({ "status": "storeManaged", "currentVersion": "0.1.0" })
        );

        let error = UpdateStatusPayload::Error {
            current_version: "0.1.0".to_string(),
            message: "network error".to_string(),
        };
        assert_eq!(
            serde_json::to_value(&error).expect("serialize error payload"),
            serde_json::json!({
                "status": "error",
                "currentVersion": "0.1.0",
                "message": "network error"
            })
        );
    }

    #[test]
    fn localizes_common_updater_network_and_timeout_errors() {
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
