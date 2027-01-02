use chrono::{DateTime, FixedOffset, Utc};

use crate::i18n::ResolvedLanguage;
use crate::sync::state::{
    CloudRegion, PersistedAccountConfig, DEFAULT_CN_CLOUD_ORIGIN, DEFAULT_GLOBAL_CLOUD_ORIGIN,
};

use super::schema::{
    validate_batch_request, LoginErrorCode, TelemetryBatchRequest, TelemetryContext,
    TelemetryErrorCode, WireTelemetryEvent, TELEMETRY_MAX_BODY_BYTES,
    TELEMETRY_MAX_EVENTS_PER_BATCH, TELEMETRY_SCHEMA_VERSION,
};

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

