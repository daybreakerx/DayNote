use serde::Serialize;

pub const UPDATER_WINDOW_LABEL: &str = "updater";
pub const UPDATER_STATE_EVENT: &str = "daynote://updater-state";

pub const STABLE_UPDATE_ENDPOINTS: &[&str] = &[
    "https://releases-note.daybreaker.cn/latest.json",
    "https://github.com/daybreakerx/DayNote/releases/latest/download/latest.json",
];
pub const BETA_UPDATE_ENDPOINTS: &[&str] = &[
    "https://releases-note.daybreaker.cn/beta.json",
    "https://daybreakerx.github.io/DayNote/beta.json",
    "https://releases-note.daybreaker.cn/latest.json",
];

pub fn resolve_updater_endpoints(receive_beta: bool) -> Vec<url::Url> {
    let raw = if receive_beta {
        BETA_UPDATE_ENDPOINTS
    } else {
        STABLE_UPDATE_ENDPOINTS
    };
    raw.iter()
        .filter_map(|endpoint| url::Url::parse(endpoint).ok())
        .collect()
}

pub const AUTO_CHECK_INTERVAL_SECS: u64 = 6 * 3600;
#[cfg_attr(debug_assertions, allow(dead_code))]
pub const STARTUP_CHECK_DELAY_SECS: u64 = 6;
#[cfg_attr(debug_assertions, allow(dead_code))]
pub const SCHEDULER_TICK_SECS: u64 = 60;
pub const WAKE_JUMP_THRESHOLD_SECS: u64 = 180;
pub const RETRY_BACKOFF_SECS: [u64; 4] = [120, 300, 900, 1800];

#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub(super) const PROGRESS_EMIT_STEP_BYTES: u64 = 64 * 1024;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub(super) const CHECK_TIMEOUT_SECS: u64 = 30;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub(super) const DOWNLOAD_TIMEOUT_SECS: u64 = 600;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckTrigger {
    Manual,
    #[cfg_attr(debug_assertions, allow(dead_code))]
    Startup,
    Periodic,
    WakeFromSleep,
    NetworkRecovery,
}

impl CheckTrigger {
    pub fn is_auto(self) -> bool {
        !matches!(self, Self::Manual)
    }

    pub fn allows_auto_popup(self) -> bool {
        matches!(
            self,
            Self::Startup | Self::WakeFromSleep | Self::NetworkRecovery
        )
    }
}

pub fn is_network_error(raw: &str) -> bool {
    let lower = raw.to_ascii_lowercase();
    lower.contains("timed out")
        || lower.contains("timeout")
        || lower.contains("dns")
        || lower.contains("failed to lookup")
        || lower.contains("error sending request")
        || lower.contains("connection refused")
        || lower.contains("connection reset")
        || lower.contains("connection closed")
        || lower.contains("network")
        || lower.contains("unreachable")
        || lower.contains("broken pipe")
        || lower.contains("unexpected eof")
        || lower.contains("reqwest")
        || lower.contains("hyper")
        || lower.contains("connect error")
}

pub fn is_version_skipped(version: &str, skipped_version: Option<&str>) -> bool {
    let trimmed = version.trim();
    if trimmed.is_empty() {
        return false;
    }
    skipped_version
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .is_some_and(|skipped| skipped == trimmed)
}

pub fn should_auto_popup_for_version(
    trigger: CheckTrigger,
    version: &str,
    notified_version: Option<&str>,
    skipped_version: Option<&str>,
) -> bool {
    if !trigger.allows_auto_popup() {
        return false;
    }
    let trimmed = version.trim();
    if trimmed.is_empty() {
        return false;
    }
    if is_version_skipped(trimmed, skipped_version) {
        return false;
    }
    let already_notified = notified_version
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .is_some_and(|notified| notified == trimmed);
    !already_notified
}

pub fn status_has_badge_update(
    status: &UpdateStatusPayload,
    skipped_version: Option<&str>,
) -> bool {
    match status {
        UpdateStatusPayload::Available { version, .. } => {
            !is_version_skipped(version, skipped_version)
        }
        UpdateStatusPayload::ReadyToInstall { .. } => true,
        _ => false,
    }
}

pub fn status_is_ready_to_install(status: &UpdateStatusPayload) -> bool {
    matches!(status, UpdateStatusPayload::ReadyToInstall { .. })
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub(super) fn localize_updater_error(raw: &str) -> String {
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum UpdateStatusPayload {
    Idle {
        #[serde(rename = "currentVersion")]
        current_version: String,
        #[serde(rename = "lastCheckedAt", skip_serializing_if = "Option::is_none")]
        last_checked_at: Option<String>,
    },
    Checking {
        #[serde(rename = "currentVersion")]
        current_version: String,
        #[serde(rename = "lastCheckedAt", skip_serializing_if = "Option::is_none")]
        last_checked_at: Option<String>,
    },
    UpToDate {
        #[serde(rename = "currentVersion")]
        current_version: String,
        #[serde(rename = "lastCheckedAt", skip_serializing_if = "Option::is_none")]
        last_checked_at: Option<String>,
    },
    StoreManaged {
        #[serde(rename = "currentVersion")]
        current_version: String,
        #[serde(rename = "lastCheckedAt", skip_serializing_if = "Option::is_none")]
        last_checked_at: Option<String>,
    },
    Available {
        #[serde(rename = "currentVersion")]
        current_version: String,
        version: String,
        date: Option<String>,
        body: Option<String>,
        #[serde(rename = "lastCheckedAt", skip_serializing_if = "Option::is_none")]
        last_checked_at: Option<String>,
    },
    Downloading {
        #[serde(rename = "currentVersion")]
        current_version: String,
        version: String,
        downloaded: u64,
        total: Option<u64>,
        #[serde(rename = "lastCheckedAt", skip_serializing_if = "Option::is_none")]
        last_checked_at: Option<String>,
    },
    ReadyToInstall {
        #[serde(rename = "currentVersion")]
        current_version: String,
        version: String,
        date: Option<String>,
        body: Option<String>,
        #[serde(rename = "lastCheckedAt", skip_serializing_if = "Option::is_none")]
        last_checked_at: Option<String>,
    },
    Installing {
        #[serde(rename = "currentVersion")]
        current_version: String,
        version: String,
        #[serde(rename = "lastCheckedAt", skip_serializing_if = "Option::is_none")]
        last_checked_at: Option<String>,
    },
    Error {
        #[serde(rename = "currentVersion")]
        current_version: String,
        message: String,
        #[serde(rename = "canRetryDownload")]
        can_retry_download: bool,
        #[serde(rename = "lastCheckedAt", skip_serializing_if = "Option::is_none")]
        last_checked_at: Option<String>,
    },
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub(super) struct DownloadedUpdate {
    pub(super) update: tauri_plugin_updater::Update,
    pub(super) bytes: Vec<u8>,
    pub(super) date: Option<String>,
    pub(super) body: Option<String>,
}
