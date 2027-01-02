use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, State, WebviewWindow};

use crate::settings::SettingsManager;
use crate::sync::state::{
    CloudRegion, DEFAULT_CN_CLOUD_ORIGIN, DEFAULT_GLOBAL_CLOUD_ORIGIN,
};
use crate::telemetry::{
    sanitize_os_version, TelemetryInstallChannel, TelemetryLocale, TelemetryPlatform,
};

use super::ensure_privileged_window;

const FEEDBACK_TIMEOUT_SECS: u64 = 12;
const FEEDBACK_MIN_CONTENT_CHARS: usize = 5;
const FEEDBACK_MAX_CONTENT_CHARS: usize = 2000;
const FEEDBACK_MAX_CONTACT_CHARS: usize = 160;
const FEEDBACK_MAX_CRASH_EXCERPT_CHARS: usize = 2500;
/// Safe upper bound below server's body limit so worst-case CJK + escaped crash logs never hit 413.
const FEEDBACK_MAX_WIRE_BYTES: usize = 15_500;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FeedbackContextPayload {
    pub app_version: String,
    pub platform: String,
    pub os_version: String,
    pub install_channel: String,
    pub locale: String,
    pub receive_beta_updates: bool,
    pub has_crash_log: bool,
    pub crash_log_excerpt: Option<String>,
    pub default_contact: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubmitFeedbackInput {
    pub category: String,
    pub content: String,
    #[serde(default)]
    pub contact: Option<String>,
    #[serde(default = "default_true")]
    pub include_diagnostics: bool,
    #[serde(default)]
    pub include_crash_log: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubmitFeedbackResponse {
    pub id: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct FeedbackWireDiagnostics {
    app_version: String,
    platform: String,
    os_version: String,
    install_channel: String,
    locale: String,
    receive_beta_updates: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct FeedbackWireRequest {
    category: String,
    content: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    contact: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    diagnostics: Option<FeedbackWireDiagnostics>,
    #[serde(skip_serializing_if = "Option::is_none")]
    crash_log_excerpt: Option<String>,
}

fn platform_wire_str(platform: TelemetryPlatform) -> &'static str {
    match platform {
        TelemetryPlatform::Windows => "windows",
        TelemetryPlatform::Macos => "macos",
        TelemetryPlatform::Linux => "linux",
    }
}

fn channel_wire_str(channel: TelemetryInstallChannel) -> &'static str {
    match channel {
        TelemetryInstallChannel::MsixStore => "msix_store",
        TelemetryInstallChannel::Nsis => "nsis",
        TelemetryInstallChannel::Scoop => "scoop",
        TelemetryInstallChannel::Other => "other",
    }
}

fn locale_wire_str(locale: TelemetryLocale) -> &'static str {
    match locale {
        TelemetryLocale::ZhCn => "zh-CN",
        TelemetryLocale::En => "en",
    }
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        text.to_string()
    } else {
        text.chars().take(max_chars).collect()
    }
}

fn resolve_feedback_origin(app: &AppHandle) -> String {
    if let Some(sync) = app.try_state::<crate::sync::SyncManager>() {
        let snap = sync.snapshot(app);
        let origin = snap.cloud_origin.trim().trim_end_matches('/');
        if !origin.is_empty() {
            return origin.to_string();
        }
    }
    let fallback = match CloudRegion::default_for_locale() {
        CloudRegion::Cn => DEFAULT_CN_CLOUD_ORIGIN,
        CloudRegion::Global => DEFAULT_GLOBAL_CLOUD_ORIGIN,
    };
    fallback.trim_end_matches('/').to_string()
}

fn collect_feedback_diagnostics(
    app: &AppHandle,
    settings_manager: &SettingsManager,
) -> FeedbackWireDiagnostics {
    FeedbackWireDiagnostics {
        app_version: app.package_info().version.to_string(),
        platform: platform_wire_str(TelemetryPlatform::current()).to_string(),
        os_version: sanitize_os_version(&crate::platform::os_version_string()),
        install_channel: channel_wire_str(TelemetryInstallChannel::detect()).to_string(),
        locale: locale_wire_str(TelemetryLocale::from(crate::i18n::current_language())).to_string(),
        receive_beta_updates: settings_manager.receive_beta_updates(),
    }
}

#[tauri::command]
pub async fn get_feedback_context(
    app: AppHandle,
    window: WebviewWindow,
    settings_manager: State<'_, SettingsManager>,
) -> Result<FeedbackContextPayload, String> {
    ensure_privileged_window(&window)?;
    let diag = collect_feedback_diagnostics(&app, &settings_manager);
    let config_dir = settings_manager.config_dir();
    let crash_log_excerpt = crate::recovery::extract_recent_crash_excerpt(&config_dir, None)
        .map(|s| truncate_chars(&s, FEEDBACK_MAX_CRASH_EXCERPT_CHARS));
    let default_contact = app
        .try_state::<crate::sync::SyncManager>()
        .and_then(|sync| {
            let snap = sync.snapshot(&app);
            if snap.logged_in {
                snap.email
                    .map(|e| e.trim().to_string())
                    .filter(|e| !e.is_empty())
            } else {
                None
            }
        });

    Ok(FeedbackContextPayload {
        app_version: diag.app_version,
        platform: diag.platform,
        os_version: diag.os_version,
        install_channel: diag.install_channel,
        locale: diag.locale,
        receive_beta_updates: diag.receive_beta_updates,
        has_crash_log: crash_log_excerpt.is_some(),
        crash_log_excerpt,
        default_contact,
    })
}

#[tauri::command]
pub async fn submit_feedback(
    app: AppHandle,
    window: WebviewWindow,
    settings_manager: State<'_, SettingsManager>,
    input: SubmitFeedbackInput,
) -> Result<SubmitFeedbackResponse, String> {
    ensure_privileged_window(&window)?;

    let category = match input.category.trim() {
        "bug" => "bug".to_string(),
        "feature" => "feature".to_string(),
        "other" => "other".to_string(),
        _ => {
            return Err(crate::i18n::pick("无效的反馈类型", "Invalid feedback category").to_string())
        }
    };

    let content = input.content.trim().to_string();
    let content_len = content.chars().count();
    if content_len < FEEDBACK_MIN_CONTENT_CHARS {
        return Err(crate::i18n::pick(
            "请至少输入 5 个字的反馈内容",
            "Please enter at least 5 characters",
        )
        .to_string());
    }
    if content_len > FEEDBACK_MAX_CONTENT_CHARS {
        return Err(crate::i18n::pick(
            "反馈内容不能超过 2000 字",
            "Feedback must be 2000 characters or fewer",
        )
        .to_string());
    }

    let contact = input
        .contact
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| truncate_chars(s, FEEDBACK_MAX_CONTACT_CHARS));

    let diagnostics = if input.include_diagnostics {
        Some(collect_feedback_diagnostics(&app, &settings_manager))
    } else {
        None
    };

    let crash_log_excerpt = if input.include_crash_log {
        let config_dir = settings_manager.config_dir();
        crate::recovery::extract_recent_crash_excerpt(&config_dir, None)
            .map(|s| truncate_chars(&s, FEEDBACK_MAX_CRASH_EXCERPT_CHARS))
    } else {
        None
    };

    let origin = resolve_feedback_origin(&app);
    let url = format!("{origin}/v1/feedback");

    let mut wire = FeedbackWireRequest {
        category,
        content,
        contact,
        diagnostics,
        crash_log_excerpt,
    };

    fit_wire_payload_bytes(&mut wire, FEEDBACK_MAX_WIRE_BYTES);

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(FEEDBACK_TIMEOUT_SECS))
        .build()
        .map_err(|e| e.to_string())?;

    let resp = client.post(&url).json(&wire).send().await.map_err(|_| {
        crate::i18n::pick(
            "提交失败，请检查网络连接后重试",
            "Failed to send feedback. Check your network connection and try again.",
        )
        .to_string()
    })?;

    let status = resp.status();
    if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
        return Err(crate::i18n::pick(
            "提交过于频繁，请稍后再试",
            "Too many submissions. Please wait a few minutes and try again.",
        )
        .to_string());
    }
    if status == reqwest::StatusCode::PAYLOAD_TOO_LARGE {
        return Err(crate::i18n::pick(
            "提交内容体积超出限制，请精简描述或取消附带日志后重试",
            "Feedback payload is too large. Please shorten the text or uncheck the crash log.",
        )
        .to_string());
    }

    if !status.is_success() {
        let body = resp.text().await.unwrap_or_default();
        let detail = extract_server_error_message(&body);
        return Err(format!(
            "{} (HTTP {}){}",
            crate::i18n::pick("提交反馈失败", "Failed to submit feedback"),
            status.as_u16(),
            detail
                .map(|m| format!(": {}", truncate_chars(&m, 160)))
                .unwrap_or_default()
        ));
    }

    resp.json::<SubmitFeedbackResponse>().await.map_err(|_| {
        crate::i18n::pick(
            "服务返回格式异常，请稍后重试",
            "Unexpected response from feedback server.",
        )
        .to_string()
    })
}

fn fit_wire_payload_bytes(wire: &mut FeedbackWireRequest, max_bytes: usize) {
    let current_len = serde_json::to_vec(wire).map(|v| v.len()).unwrap_or(0);
    if current_len <= max_bytes {
        return;
    }
    let Some(mut excerpt) = wire.crash_log_excerpt.take() else {
        return;
    };
    let mut char_limit = excerpt.chars().count();
    while char_limit > 0 {
        char_limit = char_limit.saturating_sub(256);
        if char_limit == 0 {
            wire.crash_log_excerpt = None;
            return;
        }
        excerpt = truncate_chars(&excerpt, char_limit);
        wire.crash_log_excerpt = Some(excerpt.clone());
        if serde_json::to_vec(wire)
            .map(|v| v.len() <= max_bytes)
            .unwrap_or(true)
        {
            return;
        }
    }
    wire.crash_log_excerpt = None;
}

fn extract_server_error_message(body: &str) -> Option<String> {
    let trimmed = body.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(json) = serde_json::from_str::<serde_json::Value>(trimmed) {
        if let Some(msg) = json
            .get("error")
            .and_then(|e| e.get("message"))
            .and_then(|m| m.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            return Some(msg.to_string());
        }
        return None;
    }
    Some(trimmed.to_string())
}
