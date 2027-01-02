mod classifier;
mod manager;
mod schema;
mod storage;
#[cfg(test)]
mod tests;

#[allow(unused_imports)]
pub use classifier::{
    calendar_date_for_edition, classify_login_error_code, classify_sync_error_code,
    classify_updater_error_code, resolve_edition_for_context, resolve_telemetry_origin,
    resolve_telemetry_origin_for, split_into_batches, split_into_batches_with_limits,
    validate_telemetry_debug_url,
};
#[allow(unused_imports)]
pub use manager::{record_error, record_event, TelemetryManager};
#[allow(unused_imports)]
pub use schema::{
    is_valid_os_version, is_valid_semver, sanitize_os_version, validate_batch_request,
    AppLaunchProps, CloudLoginResultProps, CloudLoginStartedProps, CloudOnboardingShownProps,
    CloudSyncStateChangedProps, ConsecutiveCrashesBucket, DockExpandTrigger, DockExpandedProps,
    DockHideModeChangedProps, DockToggleAction, DockToggleEdge, DockToggledProps, DocumentMode,
    DocumentModeToggledProps, DocumentOpenSource, DocumentOpenedProps, EmptyProps, ErrorDomain,
    ErrorOccurredProps, FrontendTelemetryEvent, GlobalShortcutAction, GlobalShortcutTriggeredProps,
    LaunchMode, LoginErrorCode, LoginOutcome, NoteCountBucket, OnboardingEntry, PanicObservedProps,
    SafeModeReason, SyncStateAction, TabActionKind, TabActionProps, TelemetryBatchRequest,
    TelemetryContext, TelemetryDockHideMode, TelemetryErrorCode, TelemetryEvent,
    TelemetryInstallChannel, TelemetryLocale, TelemetryPlatform, TelemetryRegion,
    UncleanExitDetectedProps, WireTelemetryEvent, TELEMETRY_FLUSH_THRESHOLD_EVENTS,
    TELEMETRY_INITIAL_FLUSH_DELAY_SECS, TELEMETRY_MAX_BODY_BYTES, TELEMETRY_MAX_BUCKETS,
    TELEMETRY_MAX_EVENTS_PER_BATCH, TELEMETRY_MAX_EVENT_COUNT, TELEMETRY_PERIODIC_FLUSH_SECS,
    TELEMETRY_POST_TIMEOUT_SECS, TELEMETRY_SCHEMA_VERSION,
};
