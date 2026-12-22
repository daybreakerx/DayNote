//! 云端守卫错误识别。
//!
//! 桌面端同步层统一用 `Result<_, String>` 传递错误，网络层普遍以
//! `HTTP_{status}:{body}` 的形式保留响应体。这里负责把响应体解析成
//! 「需要停止同步循环」的守卫错误，避免后台死循环刷接口。
//!
//! - `403 ACCOUNT_DELETION_PENDING`：账号处于 7 天注销冷静期，业务接口全部拒绝。
//!   `details.deletionScheduledAt` 给出计划清除时间。
//! - `401 SESSION_REVOKED`：会话被其他设备踢出或换绑邮箱踢出，
//!   继续拿被吊销的 refresh token 重试没有意义。

use serde::Deserialize;

pub const ACCOUNT_DELETION_PENDING: &str = "ACCOUNT_DELETION_PENDING";
pub const SESSION_REVOKED: &str = "SESSION_REVOKED";

/// 需要停止同步重试循环的守卫错误。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CloudGuard {
    /// 账号处于注销冷静期，`scheduled_at` 为计划清除时间（ISO 8601）。
    DeletionPending { scheduled_at: Option<String> },
    /// 会话已被吊销，需要重新登录。
    SessionRevoked,
}

#[derive(Debug, Deserialize)]
struct ErrorEnvelope {
    error: Option<ErrorBody>,
}

#[derive(Debug, Deserialize)]
struct ErrorBody {
    code: Option<String>,
    details: Option<ErrorDetails>,
}

#[derive(Debug, Deserialize)]
struct ErrorDetails {
    #[serde(rename = "deletionScheduledAt")]
    deletion_scheduled_at: Option<String>,
}

fn parse_envelope(body: &str) -> Option<ErrorBody> {
    serde_json::from_str::<ErrorEnvelope>(body).ok()?.error
}

/// 提取云端错误响应体中的 `error.code`。
pub fn extract_error_code(body: &str) -> Option<String> {
    parse_envelope(body)?.code
}

/// 提取 `error.details.deletionScheduledAt`。
pub fn extract_deletion_scheduled_at(body: &str) -> Option<String> {
    parse_envelope(body)?
        .details
        .and_then(|d| d.deletion_scheduled_at)
}

/// 按 HTTP 状态码 + 响应体识别守卫错误。
pub fn classify_response(status: u16, body: &str) -> Option<CloudGuard> {
    let code = extract_error_code(body)?;
    match code.as_str() {
        ACCOUNT_DELETION_PENDING if status == 403 => Some(CloudGuard::DeletionPending {
            scheduled_at: extract_deletion_scheduled_at(body),
        }),
        SESSION_REVOKED if status == 401 => Some(CloudGuard::SessionRevoked),
        _ => None,
    }
}

/// 从 `HTTP_{status}:{body}` 形式的错误串中识别守卫错误。
pub fn classify_error_message(err: &str) -> Option<CloudGuard> {
    let rest = err.strip_prefix("HTTP_")?;
    let (status_str, body) = rest.split_once(':')?;
    let status: u16 = status_str.parse().ok()?;
    classify_response(status, body)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DELETION_BODY: &str = r#"{"error":{"code":"ACCOUNT_DELETION_PENDING","message":"Account is scheduled for deletion and cannot perform this action","details":{"deletionScheduledAt":"2026-12-29T10:00:00.000Z"}}}"#;
    const REVOKED_BODY: &str =
        r#"{"error":{"code":"SESSION_REVOKED","message":"Session has been revoked"}}"#;

    #[test]
    fn detects_deletion_pending_with_scheduled_at() {
        assert_eq!(
            classify_response(403, DELETION_BODY),
            Some(CloudGuard::DeletionPending {
                scheduled_at: Some("2026-12-29T10:00:00.000Z".to_string()),
            })
        );
    }

    #[test]
    fn detects_deletion_pending_without_details() {
        let body = r#"{"error":{"code":"ACCOUNT_DELETION_PENDING","message":"x"}}"#;
        assert_eq!(
            classify_response(403, body),
            Some(CloudGuard::DeletionPending { scheduled_at: None })
        );
    }

    #[test]
    fn detects_session_revoked() {
        assert_eq!(
            classify_response(401, REVOKED_BODY),
            Some(CloudGuard::SessionRevoked)
        );
    }

    #[test]
    fn ignores_guard_codes_on_unexpected_status() {
        assert_eq!(classify_response(401, DELETION_BODY), None);
        assert_eq!(classify_response(403, REVOKED_BODY), None);
    }

    #[test]
    fn ignores_unrelated_errors() {
        assert_eq!(
            classify_response(403, r#"{"error":{"code":"NOTE_QUOTA_EXCEEDED"}}"#),
            None
        );
        assert_eq!(classify_response(401, r#"{"error":{"code":"TOKEN_INVALID"}}"#), None);
        assert_eq!(classify_response(500, "Internal Server Error"), None);
        assert_eq!(classify_response(403, "not json"), None);
    }

    #[test]
    fn classifies_error_message_prefixes() {
        assert_eq!(
            classify_error_message(&format!("HTTP_403:{DELETION_BODY}")),
            Some(CloudGuard::DeletionPending {
                scheduled_at: Some("2026-12-29T10:00:00.000Z".to_string()),
            })
        );
        assert_eq!(
            classify_error_message(&format!("HTTP_401:{REVOKED_BODY}")),
            Some(CloudGuard::SessionRevoked)
        );
    }

    #[test]
    fn ignores_non_http_error_messages() {
        assert_eq!(classify_error_message("拉取云端变更失败: timeout"), None);
        assert_eq!(classify_error_message("HTTP_403"), None);
        assert_eq!(classify_error_message("HTTP_abc:{}"), None);
    }

    #[test]
    fn extracts_code_and_details() {
        assert_eq!(
            extract_error_code(DELETION_BODY).as_deref(),
            Some(ACCOUNT_DELETION_PENDING)
        );
        assert_eq!(
            extract_deletion_scheduled_at(DELETION_BODY).as_deref(),
            Some("2026-12-29T10:00:00.000Z")
        );
        assert_eq!(extract_error_code("plain text"), None);
    }
}
