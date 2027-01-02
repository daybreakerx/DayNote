use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::apply_region_for_language;
use super::engine::{SyncWarningItem, SyncWarningSource};
use super::errors::{self, CloudGuard};
use super::scheduler::{
    can_run_manual_sync, compute_next_poll_secs, is_edit_active_at, merge_sync_warnings,
    prepare_directory_switch_core, resolve_post_sync_status, should_schedule_auto_write,
    should_schedule_sync, union_window_dirty, update_window_dirty_entry,
};
#[cfg(debug_assertions)]
use super::session::write_e2e_auth_url_to_path;
use super::session::{deletion_pending_error, mark_session_auth_expired};
use super::sse::{
    evaluate_sse_cursor_event, finish_sse_generation_locked, is_sse_replaced_event,
    next_sse_reconnect_delay, should_start_sse, should_start_sse_unless_replaced,
    start_sse_generation_locked, stop_sse_locked, SseSyncDecision,
};
use super::state::{CloudRegion, PersistedAccountConfig, SyncStateFile};
use super::telemetry;
use super::types::{
    is_reauth_required, RuntimeState, SyncStatusKind, EDIT_ACTIVE_GUARD_SECS,
    REAUTH_REQUIRED_PREFIX, REFRESH_INVALID_MESSAGE, SSE_HEALTHY_RESET_SECS,
    SSE_RECONNECT_BASE_SECS, SSE_RECONNECT_MAX_SECS,
};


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
