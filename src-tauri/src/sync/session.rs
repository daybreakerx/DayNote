use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use tauri::{AppHandle, Manager};
use tokio::sync::oneshot;

use crate::platform;

use super::auth::{logout_session, refresh_session, run_loopback_pkce_login};
use super::avatar_cache;
use super::errors;
use super::keyring_store::{delete_refresh_token, load_refresh_token, save_refresh_token};
use super::sse::stop_sse_locked;
use super::types::{
    RuntimeState, SyncSnapshot, SyncStatusKind, ACCESS_TOKEN_REFRESH_MARGIN_SECS,
    REAUTH_REQUIRED_PREFIX, REFRESH_INVALID_MESSAGE,
};
use super::SyncManager;

impl SyncManager {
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

    pub(super) async fn ensure_valid_access_token(&self) -> Result<(String, String, String, String), String> {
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


    pub(super) async fn with_auth_retry<T, F, Fut>(&self, mut op: F) -> Result<T, String>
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

}

/// 清理本地会话状态（内存 + 落盘配置），返回被清理的 `account_id`。
///
/// 用于主动退出登录与会话被吊销（`SESSION_REVOKED`）两条路径。
/// 绝不删除 `.daynote/sync-state.json`，以便重新登录后无缝恢复增量同步。
/// 调用方负责删除 Keyring 中的 refresh token，并按需设置 `last_error`。
pub(super) fn clear_local_session(guard: &mut RuntimeState, config_dir: &Path) -> Option<String> {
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
pub(super) fn mark_session_auth_expired(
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
pub(super) fn deletion_pending_error(scheduled_at: Option<&str>) -> String {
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
pub(super) fn write_e2e_auth_url_to_path(path: &std::path::Path, url: &str) -> Result<(), String> {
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
pub(super) fn dispatch_login_auth_url(url: &str) -> Result<(), String> {
    if let Some(path) = std::env::var_os("DAYNOTE_E2E_AUTH_URL_FILE") {
        if !path.is_empty() {
            return write_e2e_auth_url_to_path(std::path::Path::new(&path), url);
        }
    }
    platform::open_external_url(url)
}

#[cfg(not(debug_assertions))]
pub(super) fn dispatch_login_auth_url(url: &str) -> Result<(), String> {
    platform::open_external_url(url)
}

