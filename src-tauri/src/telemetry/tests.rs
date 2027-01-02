use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

use chrono::{TimeZone, Utc};
use uuid::Uuid;

use crate::i18n::ResolvedLanguage;
use crate::recovery::PreviousBootSnapshot;
use crate::sync::state::{
    CloudRegion, PersistedAccountConfig, DEFAULT_CN_CLOUD_ORIGIN, DEFAULT_GLOBAL_CLOUD_ORIGIN,
};

use super::storage::PersistedTelemetryState;
use super::*;

fn temp_dir(prefix: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("{prefix}-{}", Uuid::new_v4().simple()));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn sample_context(edition: CloudRegion, origin: &str) -> TelemetryContext {
    TelemetryContext {
        edition,
        origin: origin.to_string(),
        app_version: "0.2.6".to_string(),
        platform: TelemetryPlatform::Windows,
        os_version: "windows_11_26100".to_string(),
        install_channel: TelemetryInstallChannel::Nsis,
        locale: match edition {
            CloudRegion::Cn => TelemetryLocale::ZhCn,
            CloudRegion::Global => TelemetryLocale::En,
        },
        is_cloud_logged_in: Some(false),
    }
}

#[test]
fn shared_v1_contract_fixture_valid_and_negative_cases() {
    let raw = include_str!("../telemetry_fixture_v1.json");
    let fixture: serde_json::Value =
        serde_json::from_str(raw).expect("fixture JSON should parse");
    assert_eq!(fixture["schemaVersion"], 1);

    let valid_cases = fixture["valid"].as_array().expect("valid array");
    assert_eq!(valid_cases.len(), 3);
    for case in valid_cases {
        let id = case["id"].as_str().unwrap();
        let payload_val = &case["payload"];
        let parsed: TelemetryBatchRequest = serde_json::from_value(payload_val.clone())
            .unwrap_or_else(|err| panic!("valid case {id} failed to deserialize: {err}"));
        validate_batch_request(&parsed)
            .unwrap_or_else(|err| panic!("valid case {id} failed validation: {err}"));

        let round_tripped = serde_json::to_value(&parsed)
            .unwrap_or_else(|err| panic!("valid case {id} failed to re-serialize: {err}"));
        assert_eq!(
            &round_tripped, payload_val,
            "valid case {id} round-trip mismatch"
        );
    }

    let invalid_cases = fixture["invalid"].as_array().expect("invalid array");
    assert_eq!(invalid_cases.len(), 12);
    for case in invalid_cases {
        let id = case["id"].as_str().unwrap();
        let payload_val = &case["payload"];
        let result = serde_json::from_value::<TelemetryBatchRequest>(payload_val.clone())
            .map_err(|e| e.to_string())
            .and_then(|req| validate_batch_request(&req));
        assert!(
            result.is_err(),
            "invalid case {id} MUST be rejected, but passed"
        );
    }
}

#[test]
fn all_16_typed_telemetry_events_serialize_and_validate_cleanly() {
    let events = vec![
        TelemetryEvent::AppLaunch(AppLaunchProps {
            launch_mode: LaunchMode::Normal,
            safe_mode_reason: None,
            note_count_bucket: Some(NoteCountBucket::SixToTwenty),
            has_docked_notes: Some(true),
        }),
        TelemetryEvent::DailyHeartbeat(EmptyProps {}),
        TelemetryEvent::CloudOnboardingShown(CloudOnboardingShownProps {
            entry: OnboardingEntry::FirstRunSettings,
        }),
        TelemetryEvent::CloudLoginStarted(CloudLoginStartedProps {
            region: TelemetryRegion::Cn,
        }),
        TelemetryEvent::CloudLoginResult(CloudLoginResultProps {
            region: TelemetryRegion::Cn,
            outcome: LoginOutcome::Ok,
            error_code: None,
        }),
        TelemetryEvent::CloudSyncStateChanged(CloudSyncStateChangedProps {
            action: SyncStateAction::Enabled,
        }),
        TelemetryEvent::UncleanExitDetected(UncleanExitDetectedProps {
            consecutive_crashes: ConsecutiveCrashesBucket::Two,
            previous_version: Some("0.2.5".to_string()),
        }),
        TelemetryEvent::PanicObserved(PanicObservedProps {
            previous_version: Some("0.2.5".to_string()),
        }),
        TelemetryEvent::ErrorOccurred(ErrorOccurredProps {
            domain: ErrorDomain::Sync,
            error_code: TelemetryErrorCode::SyncTimeout,
        }),
        TelemetryEvent::DockToggled(DockToggledProps {
            action: DockToggleAction::Docked,
            edge: DockToggleEdge::Right,
            hide_mode: TelemetryDockHideMode::Strip,
        }),
        TelemetryEvent::DockHideModeChanged(DockHideModeChangedProps {
            hide_mode: TelemetryDockHideMode::Tag,
        }),
        TelemetryEvent::DockExpanded(DockExpandedProps {
            hide_mode: TelemetryDockHideMode::Tag,
            trigger: DockExpandTrigger::Hover,
        }),
        TelemetryEvent::DocumentOpened(DocumentOpenedProps {
            source: DocumentOpenSource::CliFileAssoc,
        }),
        TelemetryEvent::DocumentModeToggled(DocumentModeToggledProps {
            mode: DocumentMode::Read,
        }),
        TelemetryEvent::GlobalShortcutTriggered(GlobalShortcutTriggeredProps {
            action: GlobalShortcutAction::ShowAll,
        }),
        TelemetryEvent::TabAction(TabActionProps {
            action: TabActionKind::Merge,
        }),
    ];
    assert_eq!(events.len(), 16);

    let batch = TelemetryBatchRequest {
        schema_version: TELEMETRY_SCHEMA_VERSION,
        install_id: Uuid::new_v4().to_string(),
        app_version: "0.2.6".to_string(),
        platform: TelemetryPlatform::Windows,
        os_version: "windows_11_26100".to_string(),
        install_channel: TelemetryInstallChannel::MsixStore,
        locale: TelemetryLocale::ZhCn,
        is_cloud_logged_in: Some(true),
        events: events.into_iter().map(|e| e.to_wire(1)).collect(),
    };

    validate_batch_request(&batch).expect("all 16 typed events must validate");
    let serialized = serde_json::to_string(&batch).unwrap();
    let reparsed: TelemetryBatchRequest = serde_json::from_str(&serialized).unwrap();
    assert_eq!(reparsed, batch);
}

#[test]
fn release_origin_cannot_be_overridden_and_dev_or_e2e_defaults_silent() {
    // Production Release build ignores debug override completely
    assert_eq!(
        resolve_telemetry_origin_for(
            CloudRegion::Cn,
            false,
            false,
            false,
            Some("https://evil.example.com")
        ),
        Some(DEFAULT_CN_CLOUD_ORIGIN.to_string())
    );
    assert_eq!(
        resolve_telemetry_origin_for(
            CloudRegion::Global,
            false,
            false,
            false,
            Some("http://127.0.0.1:9999")
        ),
        Some(DEFAULT_GLOBAL_CLOUD_ORIGIN.to_string())
    );

    // Debug / dev_isolated / DAYNOTE_PROFILE_DIR default silent (None)
    assert_eq!(
        resolve_telemetry_origin_for(CloudRegion::Cn, true, true, false, None),
        None
    );
    assert_eq!(
        resolve_telemetry_origin_for(CloudRegion::Global, false, false, true, None),
        None
    );

    // Debug / E2E honors validated http/https debug URL and rejects invalid schemes
    assert_eq!(
        resolve_telemetry_origin_for(
            CloudRegion::Cn,
            true,
            true,
            false,
            Some("http://127.0.0.1:8787/")
        ),
        Some("http://127.0.0.1:8787".to_string())
    );
    assert_eq!(
        resolve_telemetry_origin_for(
            CloudRegion::Cn,
            true,
            true,
            false,
            Some("javascript:alert(1)")
        ),
        None
    );
    assert_eq!(
        resolve_telemetry_origin_for(CloudRegion::Cn, true, true, false, Some("ftp://host")),
        None
    );
}

#[test]
fn dual_cap_splitting_enforces_both_50_event_and_32kib_limits() {
    let ctx = sample_context(CloudRegion::Cn, "http://127.0.0.1:9999");
    let install_id = Uuid::new_v4().to_string();

    // 1) Count cap: 120 events -> 50 + 50 + 20
    let many_events: Vec<WireTelemetryEvent> = (0..120)
        .map(|_| {
            TelemetryEvent::TabAction(TabActionProps {
                action: TabActionKind::Switch,
            })
            .to_wire(1)
        })
        .collect();
    let batches = split_into_batches(&ctx, &install_id, many_events);
    assert_eq!(batches.len(), 3);
    assert_eq!(batches[0].events.len(), 50);
    assert_eq!(batches[1].events.len(), 50);
    assert_eq!(batches[2].events.len(), 20);
    for batch in &batches {
        assert!(batch.events.len() <= TELEMETRY_MAX_EVENTS_PER_BATCH);
        assert!(serde_json::to_vec(batch).unwrap().len() <= TELEMETRY_MAX_BODY_BYTES);
        validate_batch_request(batch).unwrap();
    }

    // 2) Byte cap: force tight byte ceiling (420 bytes) to verify byte-driven splitting
    let byte_events: Vec<WireTelemetryEvent> = (0..15)
        .map(|_| {
            TelemetryEvent::DockToggled(DockToggledProps {
                action: DockToggleAction::Docked,
                edge: DockToggleEdge::Right,
                hide_mode: TelemetryDockHideMode::Strip,
            })
            .to_wire(2)
        })
        .collect();
    let tight_batches =
        split_into_batches_with_limits(&ctx, &install_id, byte_events, 50, 420);
    assert!(tight_batches.len() > 1, "should split by byte cap");
    let total_events: usize = tight_batches.iter().map(|b| b.events.len()).sum();
    assert_eq!(total_events, 15);
    for batch in &tight_batches {
        let bytes = serde_json::to_vec(batch).unwrap().len();
        assert!(bytes <= 420, "batch bytes {bytes} exceeded 420");
        validate_batch_request(batch).unwrap();
    }
}

#[test]
fn opt_out_clears_memory_and_persisted_pending_and_blocks_new_events() {
    let dir = temp_dir("daynote-telemetry-opt-out");
    let mgr = TelemetryManager::new_with_origin_override(
        dir.clone(),
        true,
        "0.2.6".to_string(),
        Some("http://127.0.0.1:18080".to_string()),
    );
    let ctx = sample_context(CloudRegion::Cn, "http://127.0.0.1:18080");

    // Enqueue via consume_previous_boot (which persists pending_events) + normal event
    let prev = PreviousBootSnapshot {
        boot_id: Uuid::new_v4().to_string(),
        version: "0.2.5".to_string(),
        had_unclean_exit: true,
        had_panic: false,
        consecutive_crashes: 1,
    };
    assert!(mgr.consume_previous_boot(&prev, ctx.clone()));
    mgr.record_with_context(
        ctx.clone(),
        TelemetryEvent::TabAction(TabActionProps {
            action: TabActionKind::Merge,
        }),
    );

    let before = PersistedTelemetryState::load(&dir);
    assert!(!before.pending_events.is_empty());

    // Disable telemetry -> AtomicBool immediately false, memory & pending_events cleared
    mgr.set_enabled(false);
    assert!(!mgr.is_enabled());
    assert!(!mgr.enabled_flag().load(Ordering::Acquire));

    let after = PersistedTelemetryState::load(&dir);
    assert!(after.pending_events.is_empty());
    assert_eq!(after.last_reported_boot_id.as_deref(), Some(prev.boot_id.as_str()));

    // Recording while disabled is ignored
    mgr.record_with_context(
        ctx,
        TelemetryEvent::TabAction(TabActionProps {
            action: TabActionKind::Detach,
        }),
    );
    assert!(mgr.drain_batches().is_empty());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn context_pinning_and_separate_edition_install_ids() {
    let dir = temp_dir("daynote-telemetry-editions");
    let mgr = TelemetryManager::new_with_origin_override(
        dir.clone(),
        true,
        "0.2.6".to_string(),
        None,
    );

    let cn_ctx = sample_context(CloudRegion::Cn, DEFAULT_CN_CLOUD_ORIGIN);
    let global_ctx = sample_context(CloudRegion::Global, DEFAULT_GLOBAL_CLOUD_ORIGIN);

    mgr.record_with_context(
        cn_ctx.clone(),
        TelemetryEvent::GlobalShortcutTriggered(GlobalShortcutTriggeredProps {
            action: GlobalShortcutAction::NewNote,
        }),
    );
    mgr.record_with_context(
        cn_ctx.clone(),
        TelemetryEvent::GlobalShortcutTriggered(GlobalShortcutTriggeredProps {
            action: GlobalShortcutAction::NewNote,
        }),
    );
    mgr.record_with_context(
        global_ctx.clone(),
        TelemetryEvent::DocumentOpened(DocumentOpenedProps {
            source: DocumentOpenSource::Picker,
        }),
    );

    let batches = mgr.drain_batches();
    assert_eq!(batches.len(), 2);

    let cn_batch = batches
        .iter()
        .find(|(origin, _)| origin == DEFAULT_CN_CLOUD_ORIGIN)
        .expect("CN batch");
    let global_batch = batches
        .iter()
        .find(|(origin, _)| origin == DEFAULT_GLOBAL_CLOUD_ORIGIN)
        .expect("Global batch");

    assert_ne!(
        cn_batch.1.install_id, global_batch.1.install_id,
        "CN and Global must maintain independent random UUID v4 install IDs"
    );
    assert_eq!(cn_batch.1.events.len(), 1);
    assert_eq!(cn_batch.1.events[0].count(), 2);
    assert_eq!(global_batch.1.events.len(), 1);
    assert_eq!(global_batch.1.events[0].count(), 1);

    // Persisted install IDs are reused across reloads
    let mgr2 = TelemetryManager::new_with_origin_override(
        dir.clone(),
        true,
        "0.2.6".to_string(),
        None,
    );
    mgr2.record_with_context(
        cn_ctx,
        TelemetryEvent::DailyHeartbeat(EmptyProps {}),
    );
    let batches2 = mgr2.drain_batches();
    assert_eq!(batches2[0].1.install_id, cn_batch.1.install_id);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn boot_id_dedup_and_cross_version_attribution() {
    let dir = temp_dir("daynote-telemetry-boot-dedup");
    let mgr = TelemetryManager::new_with_origin_override(
        dir.clone(),
        true,
        "0.2.6".to_string(),
        Some("http://127.0.0.1:18080".to_string()),
    );
    let mut ctx = sample_context(CloudRegion::Global, "http://127.0.0.1:18080");
    ctx.is_cloud_logged_in = None; // Safe Mode omits isCloudLoggedIn

    let prev = PreviousBootSnapshot {
        boot_id: Uuid::new_v4().to_string(),
        version: "0.2.5".to_string(),
        had_unclean_exit: true,
        had_panic: true,
        consecutive_crashes: 3,
    };

    assert!(mgr.consume_previous_boot(&prev, ctx.clone()));
    // Re-consuming the same boot_id is a no-op (at-most-once)
    assert!(!mgr.consume_previous_boot(&prev, ctx.clone()));

    let batches = mgr.drain_batches();
    assert_eq!(batches.len(), 1);
    assert_eq!(batches[0].1.is_cloud_logged_in, None);
    assert_eq!(batches[0].1.events.len(), 2);

    let has_unclean = batches[0].1.events.iter().any(|e| {
        matches!(
            e,
            WireTelemetryEvent::UncleanExitDetected {
                props: UncleanExitDetectedProps {
                    consecutive_crashes: ConsecutiveCrashesBucket::ThreePlus,
                    previous_version: Some(v),
                },
                count: 1,
            } if v == "0.2.5"
        )
    });
    let has_panic = batches[0].1.events.iter().any(|e| {
        matches!(
            e,
            WireTelemetryEvent::PanicObserved {
                props: PanicObservedProps {
                    previous_version: Some(v),
                },
                count: 1,
            } if v == "0.2.5"
        )
    });
    assert!(has_unclean);
    assert!(has_panic);

    // Even after reloading TelemetryManager, same boot_id is still deduped
    let mgr2 = TelemetryManager::new_with_origin_override(
        dir.clone(),
        true,
        "0.2.6".to_string(),
        Some("http://127.0.0.1:18080".to_string()),
    );
    assert!(!mgr2.consume_previous_boot(&prev, ctx));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn daily_heartbeat_respects_edition_timezone_and_fires_once_per_day() {
    let dir = temp_dir("daynote-telemetry-heartbeat");
    let mgr = TelemetryManager::new_with_origin_override(
        dir.clone(),
        true,
        "0.2.6".to_string(),
        None,
    );
    let cn_ctx = sample_context(CloudRegion::Cn, DEFAULT_CN_CLOUD_ORIGIN);
    let global_ctx = sample_context(CloudRegion::Global, DEFAULT_GLOBAL_CLOUD_ORIGIN);

    // 2027-01-01 16:30 UTC is 2027-01-02 00:30 Asia/Shanghai (already next day in CN!)
    let t1 = Utc.with_ymd_and_hms(2027, 1, 1, 15, 30, 0).unwrap();
    let t2 = Utc.with_ymd_and_hms(2027, 1, 1, 16, 30, 0).unwrap();

    assert_eq!(calendar_date_for_edition(CloudRegion::Cn, t1), "2027-01-01");
    assert_eq!(calendar_date_for_edition(CloudRegion::Cn, t2), "2027-01-02");
    assert_eq!(calendar_date_for_edition(CloudRegion::Global, t1), "2027-01-01");
    assert_eq!(calendar_date_for_edition(CloudRegion::Global, t2), "2027-01-01");

    mgr.mark_active_today(CloudRegion::Cn, t1);
    mgr.mark_active_today(CloudRegion::Global, t1);

    // Same day -> no heartbeat
    assert!(!mgr.maybe_record_daily_heartbeat(cn_ctx.clone(), t1));
    assert!(!mgr.maybe_record_daily_heartbeat(global_ctx.clone(), t2));

    // Crossed midnight in Asia/Shanghai -> CN emits heartbeat once
    assert!(mgr.maybe_record_daily_heartbeat(cn_ctx.clone(), t2));
    assert!(!mgr.maybe_record_daily_heartbeat(cn_ctx, t2));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn install_channel_and_region_resolution_work_as_specified() {
    assert_eq!(
        TelemetryInstallChannel::detect_for(true, None, true),
        TelemetryInstallChannel::MsixStore
    );
    assert_eq!(
        TelemetryInstallChannel::detect_for(
            false,
            Some(Path::new(r"C:\Users\Alice\scoop\apps\daynote\current\daynote.exe")),
            true
        ),
        TelemetryInstallChannel::Scoop
    );
    assert_eq!(
        TelemetryInstallChannel::detect_for(
            false,
            Some(Path::new(r"C:\Program Files\DayNote\daynote.exe")),
            true
        ),
        TelemetryInstallChannel::Nsis
    );
    assert_eq!(
        TelemetryInstallChannel::detect_for(false, None, false),
        TelemetryInstallChannel::Other
    );

    let mut acc = PersistedAccountConfig::default();
    acc.region = CloudRegion::Cn;
    acc.region_manually_selected = false;
    acc.account_id = None;
    // Never manually selected -> follows locale
    assert_eq!(
        resolve_edition_for_context(&acc, ResolvedLanguage::En),
        CloudRegion::Global
    );
    // Manually selected -> respects persisted region
    acc.region_manually_selected = true;
    assert_eq!(
        resolve_edition_for_context(&acc, ResolvedLanguage::En),
        CloudRegion::Cn
    );
}
