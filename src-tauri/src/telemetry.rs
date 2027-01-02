use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use chrono::{DateTime, FixedOffset, Utc};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};
use tokio::sync::Notify;
use tokio::task::AbortHandle;
use uuid::Uuid;

use crate::i18n::ResolvedLanguage;
use crate::recovery::{PreviousBootSnapshot, RecoveryReason};
use crate::settings::DockHideMode;
use crate::sync::state::{
    CloudRegion, PersistedAccountConfig, DEFAULT_CN_CLOUD_ORIGIN, DEFAULT_GLOBAL_CLOUD_ORIGIN,
};

pub const TELEMETRY_SCHEMA_VERSION: u8 = 1;
pub const TELEMETRY_MAX_EVENTS_PER_BATCH: usize = 50;
pub const TELEMETRY_MAX_EVENT_COUNT: u32 = 10_000;
pub const TELEMETRY_MAX_BODY_BYTES: usize = 32 * 1024;
pub const TELEMETRY_MAX_BUCKETS: usize = 200;
pub const TELEMETRY_FLUSH_THRESHOLD_EVENTS: usize = 30;
pub const TELEMETRY_INITIAL_FLUSH_DELAY_SECS: u64 = 15;
pub const TELEMETRY_PERIODIC_FLUSH_SECS: u64 = 30 * 60;
pub const TELEMETRY_POST_TIMEOUT_SECS: u64 = 5;

const TELEMETRY_FILE_NAME: &str = "telemetry.json";
const MAX_FRONTEND_ERRORS_PER_CODE_PER_SESSION: usize = 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TelemetryPlatform {
    Windows,
    Macos,
    Linux,
}

impl TelemetryPlatform {
    pub fn current() -> Self {
        #[cfg(target_os = "windows")]
        {
            Self::Windows
        }
        #[cfg(target_os = "macos")]
        {
            Self::Macos
        }
        #[cfg(target_os = "linux")]
        {
            Self::Linux
        }
        #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
        {
            Self::Windows
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TelemetryInstallChannel {
    MsixStore,
    Nsis,
    Scoop,
    Other,
}

impl TelemetryInstallChannel {
    pub fn detect() -> Self {
        let exe_path = std::env::current_exe().ok();
        Self::detect_for(
            crate::platform::is_packaged_msix(),
            exe_path.as_deref(),
            cfg!(target_os = "windows"),
        )
    }

    pub fn detect_for(is_msix: bool, exe_path: Option<&Path>, is_windows: bool) -> Self {
        if is_msix {
            return Self::MsixStore;
        }
        if let Some(path) = exe_path {
            let lower = path.to_string_lossy().to_ascii_lowercase();
            if lower.contains(r"\scoop\apps\daynote\") || lower.contains("/scoop/apps/daynote/") {
                return Self::Scoop;
            }
        }
        if is_windows {
            Self::Nsis
        } else {
            Self::Other
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TelemetryLocale {
    #[serde(rename = "zh-CN")]
    ZhCn,
    #[serde(rename = "en")]
    En,
}

impl From<ResolvedLanguage> for TelemetryLocale {
    fn from(lang: ResolvedLanguage) -> Self {
        match lang {
            ResolvedLanguage::ZhCn => Self::ZhCn,
            ResolvedLanguage::En => Self::En,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TelemetryRegion {
    Cn,
    Global,
}

impl From<CloudRegion> for TelemetryRegion {
    fn from(region: CloudRegion) -> Self {
        match region {
            CloudRegion::Cn => Self::Cn,
            CloudRegion::Global => Self::Global,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LaunchMode {
    Normal,
    Autostart,
    DocumentOnly,
    SafeMode,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SafeModeReason {
    CrashLoop,
    Cli,
    Shift,
}

impl From<RecoveryReason> for SafeModeReason {
    fn from(reason: RecoveryReason) -> Self {
        match reason {
            RecoveryReason::CrashLoop => Self::CrashLoop,
            RecoveryReason::CliFlag => Self::Cli,
            RecoveryReason::ShiftKey => Self::Shift,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum NoteCountBucket {
    #[serde(rename = "0")]
    Zero,
    #[serde(rename = "1-5")]
    OneToFive,
    #[serde(rename = "6-20")]
    SixToTwenty,
    #[serde(rename = "21+")]
    TwentyOnePlus,
}

impl NoteCountBucket {
    pub fn from_count(count: usize) -> Self {
        match count {
            0 => Self::Zero,
            1..=5 => Self::OneToFive,
            6..=20 => Self::SixToTwenty,
            _ => Self::TwentyOnePlus,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OnboardingEntry {
    FirstRunSettings,
    NoteWelcomeCard,
    AccountTab,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LoginOutcome {
    Ok,
    Cancelled,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LoginErrorCode {
    Network,
    Timeout,
    OauthDenied,
    StateMismatch,
    TokenExchange,
    EditionMismatch,
    LoopbackBind,
    ServerError,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SyncStateAction {
    Enabled,
    Paused,
    Resumed,
    LoggedOut,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ConsecutiveCrashesBucket {
    #[serde(rename = "1")]
    One,
    #[serde(rename = "2")]
    Two,
    #[serde(rename = "3+")]
    ThreePlus,
}

impl ConsecutiveCrashesBucket {
    pub fn from_count(count: u32) -> Self {
        match count {
            0 | 1 => Self::One,
            2 => Self::Two,
            _ => Self::ThreePlus,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorDomain {
    Sync,
    Storage,
    Updater,
    Window,
    Frontend,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TelemetryErrorCode {
    SyncNetwork,
    SyncTimeout,
    SyncAuthExpired,
    SyncQuotaExceeded,
    SyncConflict,
    SyncServerError,
    StorageIo,
    StoragePermission,
    StorageParse,
    StorageAtomicWrite,
    UpdaterCheckFailed,
    UpdaterDownloadFailed,
    UpdaterVerifyFailed,
    UpdaterInstallFailed,
    WindowCreateFailed,
    WindowBoundsFailed,
    WindowDockFailed,
    WindowWebviewCrash,
    FrontendRenderError,
    FrontendIpcError,
    FrontendUnhandledRejection,
    Unknown,
}

impl TelemetryErrorCode {
    pub fn is_allowed_for_frontend(self) -> bool {
        matches!(
            self,
            Self::FrontendRenderError
                | Self::FrontendIpcError
                | Self::FrontendUnhandledRejection
                | Self::Unknown
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DockToggleAction {
    Docked,
    Undocked,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DockToggleEdge {
    Left,
    Right,
    Top,
}

impl From<daynote_core::DockEdge> for DockToggleEdge {
    fn from(edge: daynote_core::DockEdge) -> Self {
        match edge {
            daynote_core::DockEdge::Left => Self::Left,
            daynote_core::DockEdge::Right => Self::Right,
            daynote_core::DockEdge::Top => Self::Top,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TelemetryDockHideMode {
    Strip,
    Tag,
}

impl From<DockHideMode> for TelemetryDockHideMode {
    fn from(mode: DockHideMode) -> Self {
        match mode {
            DockHideMode::Strip => Self::Strip,
            DockHideMode::Tag => Self::Tag,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DockExpandTrigger {
    Hover,
    Toolbar,
    Tray,
    PauseToggle,
    ShowAll,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DocumentOpenSource {
    CliFileAssoc,
    Picker,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DocumentMode {
    Edit,
    Read,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GlobalShortcutAction {
    NewNote,
    ShowAll,
    HideAll,
    CheatSheet,
}

impl From<crate::settings::ShortcutAction> for GlobalShortcutAction {
    fn from(action: crate::settings::ShortcutAction) -> Self {
        match action {
            crate::settings::ShortcutAction::NewNote => Self::NewNote,
            crate::settings::ShortcutAction::ShowAll => Self::ShowAll,
            crate::settings::ShortcutAction::HideAll => Self::HideAll,
            crate::settings::ShortcutAction::CheatSheet => Self::CheatSheet,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TabActionKind {
    NewInGroup,
    Switch,
    Merge,
    Detach,
}

// ─── Strict Event Props Structs ────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AppLaunchProps {
    pub launch_mode: LaunchMode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub safe_mode_reason: Option<SafeModeReason>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note_count_bucket: Option<NoteCountBucket>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub has_docked_notes: Option<bool>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EmptyProps {}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CloudOnboardingShownProps {
    pub entry: OnboardingEntry,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CloudLoginStartedProps {
    pub region: TelemetryRegion,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CloudLoginResultProps {
    pub region: TelemetryRegion,
    pub outcome: LoginOutcome,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_code: Option<LoginErrorCode>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CloudSyncStateChangedProps {
    pub action: SyncStateAction,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UncleanExitDetectedProps {
    pub consecutive_crashes: ConsecutiveCrashesBucket,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous_version: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PanicObservedProps {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous_version: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ErrorOccurredProps {
    pub domain: ErrorDomain,
    pub error_code: TelemetryErrorCode,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DockToggledProps {
    pub action: DockToggleAction,
    pub edge: DockToggleEdge,
    pub hide_mode: TelemetryDockHideMode,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DockHideModeChangedProps {
    pub hide_mode: TelemetryDockHideMode,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DockExpandedProps {
    pub hide_mode: TelemetryDockHideMode,
    pub trigger: DockExpandTrigger,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DocumentOpenedProps {
    pub source: DocumentOpenSource,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DocumentModeToggledProps {
    pub mode: DocumentMode,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GlobalShortcutTriggeredProps {
    pub action: GlobalShortcutAction,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TabActionProps {
    pub action: TabActionKind,
}

// ─── Typed TelemetryEvent & Wire Representation ────────────────────────────

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "name", content = "props", rename_all = "snake_case")]
pub enum TelemetryEvent {
    AppLaunch(AppLaunchProps),
    DailyHeartbeat(EmptyProps),
    CloudOnboardingShown(CloudOnboardingShownProps),
    CloudLoginStarted(CloudLoginStartedProps),
    CloudLoginResult(CloudLoginResultProps),
    CloudSyncStateChanged(CloudSyncStateChangedProps),
    UncleanExitDetected(UncleanExitDetectedProps),
    PanicObserved(PanicObservedProps),
    ErrorOccurred(ErrorOccurredProps),
    DockToggled(DockToggledProps),
    DockHideModeChanged(DockHideModeChangedProps),
    DockExpanded(DockExpandedProps),
    DocumentOpened(DocumentOpenedProps),
    DocumentModeToggled(DocumentModeToggledProps),
    GlobalShortcutTriggered(GlobalShortcutTriggeredProps),
    TabAction(TabActionProps),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "name", rename_all = "snake_case", deny_unknown_fields)]
pub enum WireTelemetryEvent {
    AppLaunch {
        props: AppLaunchProps,
        count: u32,
    },
    DailyHeartbeat {
        props: EmptyProps,
        count: u32,
    },
    CloudOnboardingShown {
        props: CloudOnboardingShownProps,
        count: u32,
    },
    CloudLoginStarted {
        props: CloudLoginStartedProps,
        count: u32,
    },
    CloudLoginResult {
        props: CloudLoginResultProps,
        count: u32,
    },
    CloudSyncStateChanged {
        props: CloudSyncStateChangedProps,
        count: u32,
    },
    UncleanExitDetected {
        props: UncleanExitDetectedProps,
        count: u32,
    },
    PanicObserved {
        props: PanicObservedProps,
        count: u32,
    },
    ErrorOccurred {
        props: ErrorOccurredProps,
        count: u32,
    },
    DockToggled {
        props: DockToggledProps,
        count: u32,
    },
    DockHideModeChanged {
        props: DockHideModeChangedProps,
        count: u32,
    },
    DockExpanded {
        props: DockExpandedProps,
        count: u32,
    },
    DocumentOpened {
        props: DocumentOpenedProps,
        count: u32,
    },
    DocumentModeToggled {
        props: DocumentModeToggledProps,
        count: u32,
    },
    GlobalShortcutTriggered {
        props: GlobalShortcutTriggeredProps,
        count: u32,
    },
    TabAction {
        props: TabActionProps,
        count: u32,
    },
}

impl TelemetryEvent {
    pub fn to_wire(self, count: u32) -> WireTelemetryEvent {
        match self {
            Self::AppLaunch(props) => WireTelemetryEvent::AppLaunch { props, count },
            Self::DailyHeartbeat(props) => WireTelemetryEvent::DailyHeartbeat { props, count },
            Self::CloudOnboardingShown(props) => {
                WireTelemetryEvent::CloudOnboardingShown { props, count }
            }
            Self::CloudLoginStarted(props) => {
                WireTelemetryEvent::CloudLoginStarted { props, count }
            }
            Self::CloudLoginResult(props) => WireTelemetryEvent::CloudLoginResult { props, count },
            Self::CloudSyncStateChanged(props) => {
                WireTelemetryEvent::CloudSyncStateChanged { props, count }
            }
            Self::UncleanExitDetected(props) => {
                WireTelemetryEvent::UncleanExitDetected { props, count }
            }
            Self::PanicObserved(props) => WireTelemetryEvent::PanicObserved { props, count },
            Self::ErrorOccurred(props) => WireTelemetryEvent::ErrorOccurred { props, count },
            Self::DockToggled(props) => WireTelemetryEvent::DockToggled { props, count },
            Self::DockHideModeChanged(props) => {
                WireTelemetryEvent::DockHideModeChanged { props, count }
            }
            Self::DockExpanded(props) => WireTelemetryEvent::DockExpanded { props, count },
            Self::DocumentOpened(props) => WireTelemetryEvent::DocumentOpened { props, count },
            Self::DocumentModeToggled(props) => {
                WireTelemetryEvent::DocumentModeToggled { props, count }
            }
            Self::GlobalShortcutTriggered(props) => {
                WireTelemetryEvent::GlobalShortcutTriggered { props, count }
            }
            Self::TabAction(props) => WireTelemetryEvent::TabAction { props, count },
        }
    }
}

impl WireTelemetryEvent {
    pub fn count(&self) -> u32 {
        match self {
            Self::AppLaunch { count, .. }
            | Self::DailyHeartbeat { count, .. }
            | Self::CloudOnboardingShown { count, .. }
            | Self::CloudLoginStarted { count, .. }
            | Self::CloudLoginResult { count, .. }
            | Self::CloudSyncStateChanged { count, .. }
            | Self::UncleanExitDetected { count, .. }
            | Self::PanicObserved { count, .. }
            | Self::ErrorOccurred { count, .. }
            | Self::DockToggled { count, .. }
            | Self::DockHideModeChanged { count, .. }
            | Self::DockExpanded { count, .. }
            | Self::DocumentOpened { count, .. }
            | Self::DocumentModeToggled { count, .. }
            | Self::GlobalShortcutTriggered { count, .. }
            | Self::TabAction { count, .. } => *count,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TelemetryBatchRequest {
    pub schema_version: u8,
    pub install_id: String,
    pub app_version: String,
    pub platform: TelemetryPlatform,
    pub os_version: String,
    pub install_channel: TelemetryInstallChannel,
    pub locale: TelemetryLocale,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_cloud_logged_in: Option<bool>,
    pub events: Vec<WireTelemetryEvent>,
}

/// Strictly validates the limited frontend-initiated telemetry event subset.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "name", content = "props", rename_all = "snake_case")]
pub enum FrontendTelemetryEvent {
    CloudOnboardingShown(CloudOnboardingShownProps),
    DocumentModeToggled(DocumentModeToggledProps),
    ErrorOccurred(ErrorOccurredProps),
}

// ─── Strict Contract Validators ────────────────────────────────────────────

pub fn is_valid_semver(raw: &str) -> bool {
    if raw.is_empty() || raw.len() > 32 {
        return false;
    }
    let (without_build, build) = match raw.split_once('+') {
        Some((head, tail)) => (head, Some(tail)),
        None => (raw, None),
    };
    if let Some(b) = build {
        if b.is_empty()
            || !b
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'.' || c == b'-')
        {
            return false;
        }
    }
    let (core, pre) = match without_build.split_once('-') {
        Some((head, tail)) => (head, Some(tail)),
        None => (without_build, None),
    };
    if let Some(p) = pre {
        if p.is_empty()
            || !p
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'.' || c == b'-')
        {
            return false;
        }
    }
    let mut parts = core.split('.');
    let Some(major) = parts.next() else {
        return false;
    };
    let Some(minor) = parts.next() else {
        return false;
    };
    let Some(patch) = parts.next() else {
        return false;
    };
    if parts.next().is_some() {
        return false;
    }
    [major, minor, patch]
        .iter()
        .all(|p| !p.is_empty() && p.bytes().all(|c| c.is_ascii_digit()))
}

pub fn is_valid_os_version(raw: &str) -> bool {
    !raw.is_empty()
        && raw.len() <= 48
        && raw
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'.' | b'-'))
}

pub fn sanitize_os_version(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len().min(48));
    for ch in raw.chars() {
        if out.len() >= 48 {
            break;
        }
        let lower = ch.to_ascii_lowercase();
        if lower.is_ascii_lowercase() || lower.is_ascii_digit() || matches!(lower, '_' | '.' | '-')
        {
            out.push(lower);
        } else if lower.is_ascii_whitespace() {
            out.push('_');
        }
    }
    if out.is_empty() {
        "unknown".to_string()
    } else {
        out
    }
}

pub fn validate_batch_request(req: &TelemetryBatchRequest) -> Result<(), String> {
    if req.schema_version != TELEMETRY_SCHEMA_VERSION {
        return Err(format!("invalid schemaVersion: {}", req.schema_version));
    }
    if Uuid::parse_str(&req.install_id).is_err() {
        return Err(format!("invalid installId UUID: {}", req.install_id));
    }
    if !is_valid_semver(&req.app_version) {
        return Err(format!("invalid appVersion semver: {}", req.app_version));
    }
    if !is_valid_os_version(&req.os_version) {
        return Err(format!("invalid osVersion: {}", req.os_version));
    }
    if req.events.is_empty() || req.events.len() > TELEMETRY_MAX_EVENTS_PER_BATCH {
        return Err(format!("invalid events length: {}", req.events.len()));
    }
    for ev in &req.events {
        let count = ev.count();
        if count < 1 || count > TELEMETRY_MAX_EVENT_COUNT {
            return Err(format!("invalid event count: {count}"));
        }
        match ev {
            WireTelemetryEvent::UncleanExitDetected { props, .. } => {
                if let Some(prev) = &props.previous_version {
                    if !is_valid_semver(prev) {
                        return Err(format!("invalid previousVersion: {prev}"));
                    }
                }
            }
            WireTelemetryEvent::PanicObserved { props, .. } => {
                if let Some(prev) = &props.previous_version {
                    if !is_valid_semver(prev) {
                        return Err(format!("invalid previousVersion: {prev}"));
                    }
                }
            }
            _ => {}
        }
    }
    Ok(())
}

// ─── Dedicated Endpoint Gating ─────────────────────────────────────────────

fn is_dev_isolated_mode() -> bool {
    if !cfg!(debug_assertions) {
        return false;
    }
    !matches!(
        std::env::var("DAYNOTE_USE_PROD_DATA").ok().as_deref(),
        Some("1" | "true" | "TRUE")
    )
}

fn has_profile_dir_env() -> bool {
    std::env::var_os("DAYNOTE_PROFILE_DIR").is_some_and(|v| !v.is_empty())
}

pub fn validate_telemetry_debug_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return None;
    }
    let parsed = reqwest::Url::parse(trimmed).ok()?;
    match parsed.scheme() {
        "http" | "https" if parsed.host_str().is_some_and(|h| !h.is_empty()) => {
            Some(trimmed.to_string())
        }
        _ => None,
    }
}

pub fn resolve_telemetry_origin_for(
    edition: CloudRegion,
    is_debug: bool,
    is_dev_isolated: bool,
    has_profile_dir: bool,
    debug_url_override: Option<&str>,
) -> Option<String> {
    if !is_debug && !is_dev_isolated && !has_profile_dir {
        return Some(match edition {
            CloudRegion::Cn => DEFAULT_CN_CLOUD_ORIGIN.to_string(),
            CloudRegion::Global => DEFAULT_GLOBAL_CLOUD_ORIGIN.to_string(),
        });
    }
    debug_url_override.and_then(validate_telemetry_debug_url)
}

pub fn resolve_telemetry_origin(edition: CloudRegion) -> Option<String> {
    let debug_override = std::env::var("DAYNOTE_TELEMETRY_DEBUG_URL").ok();
    resolve_telemetry_origin_for(
        edition,
        cfg!(debug_assertions),
        is_dev_isolated_mode(),
        has_profile_dir_env(),
        debug_override.as_deref(),
    )
}

// ─── Error Classifiers ─────────────────────────────────────────────────────

pub fn classify_login_error_code(raw: &str) -> LoginErrorCode {
    let lower = raw.to_ascii_lowercase();
    if lower.contains("access_denied")
        || lower.contains("oauth_denied")
        || lower.contains("denied")
        || raw.contains("拒绝授权")
    {
        return LoginErrorCode::OauthDenied;
    }
    if lower.contains("state") && (lower.contains("mismatch") || lower.contains("不匹配") || lower.contains("invalid")) {
        return LoginErrorCode::StateMismatch;
    }
    if lower.contains("edition_mismatch") || lower.contains("region") && lower.contains("mismatch") {
        return LoginErrorCode::EditionMismatch;
    }
    if lower.contains("loopback") || raw.contains("回环端口") || lower.contains("bind") {
        return LoginErrorCode::LoopbackBind;
    }
    if lower.contains("timed out") || lower.contains("timeout") || raw.contains("超时") {
        return LoginErrorCode::Timeout;
    }
    if lower.contains("exchange") || raw.contains("换取") || raw.contains("令牌") {
        return LoginErrorCode::TokenExchange;
    }
    if lower.contains("500") || lower.contains("502") || lower.contains("503") || lower.contains("504") {
        return LoginErrorCode::ServerError;
    }
    if lower.contains("dns")
        || lower.contains("connect")
        || lower.contains("network")
        || lower.contains("connection")
        || raw.contains("网络")
    {
        return LoginErrorCode::Network;
    }
    LoginErrorCode::Unknown
}

pub fn classify_sync_error_code(raw: &str) -> TelemetryErrorCode {
    let lower = raw.to_ascii_lowercase();
    if raw.starts_with("REAUTH_REQUIRED:")
        || lower.contains("session_revoked")
        || raw.starts_with("HTTP_401:")
    {
        return TelemetryErrorCode::SyncAuthExpired;
    }
    if lower.contains("quota") || raw.contains("配额") || raw.starts_with("HTTP_402:") {
        return TelemetryErrorCode::SyncQuotaExceeded;
    }
    if lower.contains("conflict") || raw.contains("冲突") {
        return TelemetryErrorCode::SyncConflict;
    }
    if lower.contains("timed out") || lower.contains("timeout") || raw.contains("超时") {
        return TelemetryErrorCode::SyncTimeout;
    }
    if lower.contains("500")
        || lower.contains("502")
        || lower.contains("503")
        || lower.contains("504")
        || raw.starts_with("HTTP_5")
    {
        return TelemetryErrorCode::SyncServerError;
    }
    if lower.contains("dns")
        || lower.contains("connect")
        || lower.contains("network")
        || raw.contains("网络")
    {
        return TelemetryErrorCode::SyncNetwork;
    }
    TelemetryErrorCode::Unknown
}

pub fn classify_updater_error_code(stage: &str, raw: &str) -> TelemetryErrorCode {
    let lower = raw.to_ascii_lowercase();
    if lower.contains("signature") || lower.contains("verify") || raw.contains("签名") {
        return TelemetryErrorCode::UpdaterVerifyFailed;
    }
    match stage {
        "check" => TelemetryErrorCode::UpdaterCheckFailed,
        "download" => TelemetryErrorCode::UpdaterDownloadFailed,
        "verify" => TelemetryErrorCode::UpdaterVerifyFailed,
        "install" => TelemetryErrorCode::UpdaterInstallFailed,
        _ => TelemetryErrorCode::Unknown,
    }
}

pub fn resolve_edition_for_context(
    account: &PersistedAccountConfig,
    resolved_lang: ResolvedLanguage,
) -> CloudRegion {
    if account.account_id.is_some() || account.region_manually_selected {
        account.region
    } else {
        CloudRegion::for_language(resolved_lang)
    }
}

pub fn calendar_date_for_edition(edition: CloudRegion, now_utc: DateTime<Utc>) -> String {
    match edition {
        CloudRegion::Cn => {
            let shanghai = FixedOffset::east_opt(8 * 3600).expect("UTC+8 valid");
            now_utc.with_timezone(&shanghai).format("%Y-%m-%d").to_string()
        }
        CloudRegion::Global => now_utc.format("%Y-%m-%d").to_string(),
    }
}

// ─── Pinned Context, Persistence & Dual-Cap Splitting ──────────────────────

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TelemetryContext {
    pub edition: CloudRegion,
    pub origin: String,
    pub app_version: String,
    pub platform: TelemetryPlatform,
    pub os_version: String,
    pub install_channel: TelemetryInstallChannel,
    pub locale: TelemetryLocale,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_cloud_logged_in: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PersistedPendingBucket {
    context: TelemetryContext,
    event: TelemetryEvent,
    count: u32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct PersistedTelemetryState {
    #[serde(skip_serializing_if = "Option::is_none")]
    install_id_cn: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    install_id_global: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    last_reported_boot_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    last_heartbeat_date_cn: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    last_heartbeat_date_global: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pending_events: Vec<PersistedPendingBucket>,
}

impl PersistedTelemetryState {
    fn path_for(config_dir: &Path) -> PathBuf {
        config_dir.join(TELEMETRY_FILE_NAME)
    }

    fn load(config_dir: &Path) -> Self {
        let path = Self::path_for(config_dir);
        let Ok(raw) = fs::read_to_string(&path) else {
            return Self::default();
        };
        if raw.trim().is_empty() {
            return Self::default();
        }
        serde_json::from_str::<Self>(&raw).unwrap_or_default()
    }

    fn save(&self, config_dir: &Path) -> Result<(), String> {
        let path = Self::path_for(config_dir);
        let json = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        crate::recovery::atomic_write_json(&path, &json)
    }

    fn ensure_install_id(&mut self, edition: CloudRegion) -> (String, bool) {
        let slot = match edition {
            CloudRegion::Cn => &mut self.install_id_cn,
            CloudRegion::Global => &mut self.install_id_global,
        };
        if let Some(existing) = slot.as_deref().filter(|id| Uuid::parse_str(id).is_ok()) {
            return (existing.to_string(), false);
        }
        let fresh = Uuid::new_v4().to_string();
        *slot = Some(fresh.clone());
        (fresh, true)
    }

    fn last_heartbeat_date(&self, edition: CloudRegion) -> Option<&str> {
        match edition {
            CloudRegion::Cn => self.last_heartbeat_date_cn.as_deref(),
            CloudRegion::Global => self.last_heartbeat_date_global.as_deref(),
        }
    }

    fn set_last_heartbeat_date(&mut self, edition: CloudRegion, date: String) {
        match edition {
            CloudRegion::Cn => self.last_heartbeat_date_cn = Some(date),
            CloudRegion::Global => self.last_heartbeat_date_global = Some(date),
        }
    }
}

/// Splits a context partition's wire events into one or more batches, guaranteeing BOTH
/// `events.len() <= 50` AND serialized JSON size `<= 32 * 1024` bytes.
pub fn split_into_batches(
    ctx: &TelemetryContext,
    install_id: &str,
    events: Vec<WireTelemetryEvent>,
) -> Vec<TelemetryBatchRequest> {
    split_into_batches_with_limits(
        ctx,
        install_id,
        events,
        TELEMETRY_MAX_EVENTS_PER_BATCH,
        TELEMETRY_MAX_BODY_BYTES,
    )
}

pub fn split_into_batches_with_limits(
    ctx: &TelemetryContext,
    install_id: &str,
    events: Vec<WireTelemetryEvent>,
    max_events: usize,
    max_bytes: usize,
) -> Vec<TelemetryBatchRequest> {
    if events.is_empty() || max_events == 0 {
        return Vec::new();
    }

    let make_batch = |batch_events: Vec<WireTelemetryEvent>| TelemetryBatchRequest {
        schema_version: TELEMETRY_SCHEMA_VERSION,
        install_id: install_id.to_string(),
        app_version: ctx.app_version.clone(),
        platform: ctx.platform,
        os_version: ctx.os_version.clone(),
        install_channel: ctx.install_channel,
        locale: ctx.locale,
        is_cloud_logged_in: ctx.is_cloud_logged_in,
        events: batch_events,
    };

    let mut out = Vec::new();
    let mut current: Vec<WireTelemetryEvent> = Vec::new();

    for ev in events {
        if current.len() >= max_events {
            let batch = make_batch(std::mem::take(&mut current));
            if validate_batch_request(&batch).is_ok() {
                out.push(batch);
            }
        }

        current.push(ev);
        let candidate = make_batch(current.clone());
        let byte_len = serde_json::to_vec(&candidate).map(|v| v.len()).unwrap_or(usize::MAX);
        if byte_len > max_bytes {
            let popped = current.pop().expect("just pushed");
            if !current.is_empty() {
                let batch = make_batch(std::mem::take(&mut current));
                if validate_batch_request(&batch).is_ok() {
                    out.push(batch);
                }
            }
            // Start a fresh batch with the popped event if it fits on its own.
            let single = make_batch(vec![popped.clone()]);
            let single_len = serde_json::to_vec(&single).map(|v| v.len()).unwrap_or(usize::MAX);
            if single_len <= max_bytes {
                current.push(popped);
            }
        }
    }

    if !current.is_empty() {
        let batch = make_batch(current);
        if validate_batch_request(&batch).is_ok() {
            out.push(batch);
        }
    }

    out
}

#[derive(Debug, Clone)]
struct BucketEntry {
    count: u32,
    first_seq: u64,
}

struct TelemetryInner {
    persisted: PersistedTelemetryState,
    buckets: HashMap<(TelemetryContext, TelemetryEvent), BucketEntry>,
    next_seq: u64,
    onboarding_seen: HashSet<OnboardingEntry>,
    frontend_error_counts: HashMap<TelemetryErrorCode, usize>,
}

impl TelemetryInner {
    fn insert_bucket(&mut self, ctx: TelemetryContext, event: TelemetryEvent, add_count: u32) -> usize {
        let add = add_count.clamp(1, TELEMETRY_MAX_EVENT_COUNT);
        let key = (ctx.clone(), event);
        if let Some(entry) = self.buckets.get_mut(&key) {
            entry.count = entry.count.saturating_add(add).min(TELEMETRY_MAX_EVENT_COUNT);
        } else {
            if self.buckets.len() >= TELEMETRY_MAX_BUCKETS {
                if let Some(oldest_key) = self
                    .buckets
                    .iter()
                    .min_by_key(|(_, v)| v.first_seq)
                    .map(|(k, _)| k.clone())
                {
                    self.buckets.remove(&oldest_key);
                }
            }
            let seq = self.next_seq;
            self.next_seq = self.next_seq.wrapping_add(1);
            self.buckets.insert(key, BucketEntry { count: add, first_seq: seq });
        }

        // Return current count of distinct buckets in this context partition.
        self.buckets
            .keys()
            .filter(|(c, _)| c == &ctx)
            .count()
    }

    fn export_pending(&self) -> Vec<PersistedPendingBucket> {
        let mut items: Vec<_> = self.buckets.iter().collect();
        items.sort_by_key(|(_, v)| v.first_seq);
        items
            .into_iter()
            .map(|((ctx, ev), entry)| PersistedPendingBucket {
                context: ctx.clone(),
                event: ev.clone(),
                count: entry.count,
            })
            .collect()
    }
}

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

    fn new_with_origin_override(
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

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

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
        let raw = include_str!("telemetry_fixture_v1.json");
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
}
