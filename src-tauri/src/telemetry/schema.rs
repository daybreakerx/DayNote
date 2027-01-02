use std::path::Path;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::i18n::ResolvedLanguage;
use crate::recovery::RecoveryReason;
use crate::settings::DockHideMode;
use crate::sync::state::CloudRegion;

pub const TELEMETRY_SCHEMA_VERSION: u8 = 1;
pub const TELEMETRY_MAX_EVENTS_PER_BATCH: usize = 50;
pub const TELEMETRY_MAX_EVENT_COUNT: u32 = 10_000;
pub const TELEMETRY_MAX_BODY_BYTES: usize = 32 * 1024;
pub const TELEMETRY_MAX_BUCKETS: usize = 200;
pub const TELEMETRY_FLUSH_THRESHOLD_EVENTS: usize = 30;
pub const TELEMETRY_INITIAL_FLUSH_DELAY_SECS: u64 = 15;
pub const TELEMETRY_PERIODIC_FLUSH_SECS: u64 = 30 * 60;
pub const TELEMETRY_POST_TIMEOUT_SECS: u64 = 5;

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
