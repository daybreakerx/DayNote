use std::sync::Arc;
use std::time::{Duration, Instant};

use futures_util::StreamExt;
use tauri::{AppHandle, Manager};
use tokio::sync::oneshot;

use super::errors::{self, CloudGuard};
use super::keyring_store::delete_refresh_token;
use super::scheduler::{current_notes_dir, should_schedule_sync};
use super::session::mark_session_auth_expired;
use super::state::{PersistedAccountConfig, SyncStateFile};
use super::telemetry;
use super::types::{
    is_reauth_required, RuntimeState, SyncStatusKind, DELETION_PENDING_MESSAGE,
    SESSION_REVOKED_MESSAGE, SSE_HEALTHY_RESET_SECS, SSE_READ_IDLE_TIMEOUT_SECS,
    SSE_RECONNECT_BASE_SECS, SSE_RECONNECT_MAX_SECS, SSE_TCP_KEEPALIVE_SECS,
};
use super::SyncManager;

impl SyncManager {
    pub(super) fn ensure_sse_running(&self, app: AppHandle) {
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

}

/// 计算 SSE 断流后的重连等待秒数与下一轮退避：连接稳定超过阈值后重置为基数，
/// 短连接抖动按 5 -> 10 -> 20 -> 30 指数退避并封顶。
pub(super) fn next_sse_reconnect_delay(current_backoff_secs: u64, connected_for: Duration) -> (u64, u64) {
    let base = if connected_for >= Duration::from_secs(SSE_HEALTHY_RESET_SECS) {
        SSE_RECONNECT_BASE_SECS
    } else {
        current_backoff_secs.clamp(SSE_RECONNECT_BASE_SECS, SSE_RECONNECT_MAX_SECS)
    };
    let next = (base * 2).min(SSE_RECONNECT_MAX_SECS);
    (base, next)
}


#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum SseSyncDecision {
    IgnoreStale,
    SkipSelfEcho { next_cursor: i64 },
    TriggerPull,
}

/// 防跳号的单调游标自回拉抑制决策。
pub(super) fn evaluate_sse_cursor_event(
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


/// 实时推送（SSE）是否允许建立连接。门槛与 [`should_schedule_sync`] 一致。
pub(super) fn should_start_sse(
    config: &PersistedAccountConfig,
    status: SyncStatusKind,
    paused_for_dir_switch: bool,
    already_running: bool,
) -> bool {
    !already_running && should_schedule_sync(config, status, paused_for_dir_switch)
}


pub(super) fn stop_sse_locked(guard: &mut RuntimeState) {
    guard.sse_generation = guard.sse_generation.wrapping_add(1);
    if let Some(tx) = guard.sse_stop_tx.take() {
        let _ = tx.send(());
    }
    guard.sse_connected = false;
}

pub(super) fn start_sse_generation_locked(guard: &mut RuntimeState) -> (u64, oneshot::Receiver<()>) {
    let (tx, rx) = oneshot::channel();
    guard.sse_generation = guard.sse_generation.wrapping_add(1);
    let gen = guard.sse_generation;
    guard.sse_stop_tx = Some(tx);
    (gen, rx)
}

pub(super) fn finish_sse_generation_locked(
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


pub(super) fn is_sse_replaced_event(current_event: Option<&str>) -> bool {
    matches!(current_event, Some("replaced"))
}

pub(super) fn should_start_sse_unless_replaced(
    config: &PersistedAccountConfig,
    status: SyncStatusKind,
    paused_for_dir_switch: bool,
    already_running: bool,
    sse_replaced_paused: bool,
) -> bool {
    !sse_replaced_paused && should_start_sse(config, status, paused_for_dir_switch, already_running)
}

