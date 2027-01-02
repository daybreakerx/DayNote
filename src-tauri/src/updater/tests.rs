#[cfg(not(any(target_os = "android", target_os = "ios")))]
use super::types::localize_updater_error;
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

    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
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

#[test]
fn resolves_distinct_endpoints_for_stable_and_beta_channels() {
    let stable: Vec<String> = super::types::resolve_updater_endpoints(false)
        .into_iter()
        .map(|u| u.to_string())
        .collect();
    assert_eq!(
        stable,
        vec![
            "https://releases-note.daybreaker.cn/latest.json",
            "https://github.com/daybreakerx/DayNote/releases/latest/download/latest.json",
        ]
    );

    let beta: Vec<String> = super::types::resolve_updater_endpoints(true)
        .into_iter()
        .map(|u| u.to_string())
        .collect();
    assert_eq!(
        beta,
        vec![
            "https://releases-note.daybreaker.cn/beta.json",
            "https://daybreakerx.github.io/DayNote/beta.json",
            "https://releases-note.daybreaker.cn/latest.json",
        ]
    );
}
