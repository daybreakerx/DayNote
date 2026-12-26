use std::time::Duration;

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::oneshot;
use url::Url;

const PKCE_CALLBACK_TIMEOUT_SECS: u64 = 5 * 60;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubscriptionSummary {
    pub status: String,
    pub plan_code: String,
    pub provider: String,
    pub storage_quota_bytes: i64,
    pub note_quota_count: i64,
    pub current_period_end: String,
    pub writable: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserSummary {
    pub id: String,
    pub email: String,
    pub display_name: Option<String>,
    /// HMAC 签名的头像地址（有效期约 6 小时），未设置头像时为 null。
    #[serde(default)]
    pub avatar_url: Option<String>,
    /// 账号注册时间（ISO 8601）。
    #[serde(default)]
    pub created_at: Option<String>,
    /// 注销冷静期的计划清除时间（ISO 8601）；未申请注销时为 null。
    #[serde(default)]
    pub deletion_scheduled_at: Option<String>,
    pub sync_cursor: i64,
    pub storage_used_bytes: i64,
    pub mcp_enabled: bool,
    pub subscription: Option<SubscriptionSummary>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DesktopExchangeResponse {
    pub access_token: String,
    pub refresh_token: String,
    pub expires_in: i64,
    pub device_id: String,
    pub user: UserSummary,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FeatureFlagsResponse {
    #[serde(default)]
    pub edition: Option<String>,
    #[serde(default)]
    pub flags: std::collections::HashMap<String, bool>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RefreshTokenResponse {
    pub access_token: String,
    pub refresh_token: String,
    pub expires_in: i64,
}

pub struct PkceChallenge {
    pub verifier: String,
    pub challenge: String,
    pub state: String,
}

pub fn generate_pkce_challenge() -> PkceChallenge {
    let mut verifier_bytes = [0u8; 48];
    let mut state_bytes = [0u8; 24];
    let mut rng = rand::thread_rng();
    rng.fill_bytes(&mut verifier_bytes);
    rng.fill_bytes(&mut state_bytes);

    let verifier = URL_SAFE_NO_PAD.encode(verifier_bytes);
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    let state = URL_SAFE_NO_PAD.encode(state_bytes);

    PkceChallenge {
        verifier,
        challenge,
        state,
    }
}

pub fn build_desktop_auth_url(
    origin: &str,
    challenge: &str,
    state: &str,
    redirect_uri: &str,
) -> Result<String, String> {
    let mut url = Url::parse(&format!("{}/auth/desktop", origin.trim_end_matches('/')))
        .map_err(|e| format!("{}: {e}", crate::i18n::pick("构造登录地址失败", "Failed to build sign-in URL")))?;
    url.query_pairs_mut()
        .append_pair("challenge", challenge)
        .append_pair("code_challenge_method", "S256")
        .append_pair("state", state)
        .append_pair("redirect_uri", redirect_uri);
    Ok(url.to_string())
}

/// Runs a one-shot loopback HTTP server on `127.0.0.1:<ephemeral>/callback`
/// with a 5-minute timeout and manual cancellation support.
pub async fn run_loopback_pkce_login(
    client: &reqwest::Client,
    origin: &str,
    app_version: &str,
    mut cancel_rx: oneshot::Receiver<()>,
    open_browser: impl FnOnce(&str) -> Result<(), String>,
) -> Result<DesktopExchangeResponse, String> {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|e| format!("{}: {e}", crate::i18n::pick("无法监听本地回环端口", "Failed to listen on local loopback port")))?;
    let port = listener
        .local_addr()
        .map_err(|e| format!("{}: {e}", crate::i18n::pick("获取回环端口失败", "Failed to get loopback port")))?
        .port();
    let redirect_uri = format!("http://127.0.0.1:{port}/callback");
    let pkce = generate_pkce_challenge();
    let auth_url = build_desktop_auth_url(origin, &pkce.challenge, &pkce.state, &redirect_uri)?;

    open_browser(&auth_url)?;

    let deadline = tokio::time::Instant::now() + Duration::from_secs(PKCE_CALLBACK_TIMEOUT_SECS);
    let auth_code = loop {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            return Err(crate::i18n::pick("登录授权已超时（5 分钟），请重试", "Sign-in authorization timed out (5 minutes). Please try again.").to_string());
        }

        let accept_res = tokio::select! {
            _ = &mut cancel_rx => {
                return Err(crate::i18n::login_cancelled_error().to_string());
            }
            _ = tokio::time::sleep(remaining) => {
                return Err(crate::i18n::pick("登录授权已超时（5 分钟），请重试", "Sign-in authorization timed out (5 minutes). Please try again.").to_string());
            }
            accepted = listener.accept() => accepted,
        };

        let (mut stream, _) = match accept_res {
            Ok(pair) => pair,
            Err(err) => return Err(format!("{}: {err}", crate::i18n::pick("接收回调连接失败", "Failed to accept callback connection"))),
        };

        let mut buf = vec![0u8; 4096];
        let n = match stream.read(&mut buf).await {
            Ok(n) if n > 0 => n,
            _ => continue,
        };
        let req_str = String::from_utf8_lossy(&buf[..n]);
        let Some(request_line) = req_str.lines().next() else {
            continue;
        };
        let mut parts = request_line.split_whitespace();
        let method = parts.next().unwrap_or("");
        let target = parts.next().unwrap_or("");
        if method != "GET" || !target.starts_with("/callback") {
            let _ = write_html_response(
                &mut stream,
                404,
                "Not Found",
                crate::i18n::pick("<h3>无效路径</h3>", "<h3>Invalid path</h3>"),
            )
            .await;
            continue;
        }

        let parsed_url = match Url::parse(&format!("http://127.0.0.1:{port}{target}")) {
            Ok(u) => u,
            Err(_) => {
                let _ = write_html_response(
                    &mut stream,
                    400,
                    "Bad Request",
                    crate::i18n::pick("<h3>回调参数无效</h3>", "<h3>Invalid callback parameters</h3>"),
                )
                .await;
                continue;
            }
        };

        let mut code: Option<String> = None;
        let mut state: Option<String> = None;
        let mut error_msg: Option<String> = None;
        for (k, v) in parsed_url.query_pairs() {
            match k.as_ref() {
                "code" => code = Some(v.into_owned()),
                "state" => state = Some(v.into_owned()),
                "error" => error_msg = Some(v.into_owned()),
                _ => {}
            }
        }

        if state.as_deref() != Some(pkce.state.as_str()) {
            let _ = write_html_response(
                &mut stream,
                400,
                "State Mismatch",
                crate::i18n::pick("<h2>安全校验失败</h2><p>state 不匹配，请重新发起登录。</p>", "<h2>Security Check Failed</h2><p>State mismatch. Please start signing in again.</p>"),
            )
            .await;
            continue;
        }

        if let Some(err) = error_msg {
            let _ = write_html_response(
                &mut stream,
                400,
                "Authorization Failed",
                crate::i18n::pick("<h2>授权失败</h2><p>你可以关闭此页面并在 DayNote 中重试。</p>", "<h2>Authorization Failed</h2><p>You can close this page and try again in DayNote.</p>"),
            )
            .await;
            return Err(format!("{}: {err}", crate::i18n::pick("云端拒绝授权", "Cloud authorization denied")));
        }

        let Some(raw_code) = code.filter(|c| !c.trim().is_empty()) else {
            let _ = write_html_response(
                &mut stream,
                400,
                "Missing Code",
                crate::i18n::pick("<h2>缺少授权码</h2>", "<h2>Missing authorization code</h2>"),
            )
            .await;
            continue;
        };

        let _ = write_html_response(
            &mut stream,
            200,
            "OK",
            crate::i18n::pick("<h2>登录成功</h2><p>已成功授权 DayNote 桌面端，可以安全关闭此页面。</p>", "<h2>Sign-In Successful</h2><p>DayNote desktop has been authorized. You can safely close this page.</p>"),
        )
        .await;
        break raw_code;
    };

    exchange_desktop_code(client, origin, &auth_code, &pkce.verifier, &redirect_uri, app_version)
        .await
}

async fn write_html_response(
    stream: &mut tokio::net::TcpStream,
    status: u16,
    reason: &str,
    inner_html: &str,
) -> std::io::Result<()> {
    let html_lang = crate::i18n::pick("zh-CN", "en");
    let page_title = crate::i18n::pick("DayNote 登录", "DayNote Sign In");
    let body = format!(
        "<!doctype html><html lang=\"{html_lang}\"><head><meta charset=\"utf-8\"><title>{page_title}</title>\
         <style>body{{font-family:-apple-system,BlinkMacSystemFont,'Segoe UI',sans-serif;background:#FCF6CE;color:#23201A;\
         display:flex;align-items:center;justify-content:center;min-height:100vh;margin:0;}}\
         .card{{background:#FFFDF2;border:1px solid #E7DDB0;border-radius:14px;padding:28px 34px;text-align:center;\
         box-shadow:0 12px 32px rgba(80,62,20,.12);max-width:380px;}}h2{{margin:0 0 10px;font-size:18px;}}\
         p{{margin:0;color:#7A725A;font-size:13px;line-height:1.6;}}</style></head><body><div class=\"card\">{inner_html}</div></body></html>"
    );
    let response = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(response.as_bytes()).await?;
    stream.shutdown().await
}

fn current_platform() -> &'static str {
    #[cfg(target_os = "windows")]
    {
        "windows"
    }
    #[cfg(target_os = "macos")]
    {
        "macos"
    }
    #[cfg(target_os = "linux")]
    {
        "linux"
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    {
        "windows"
    }
}

fn current_device_name() -> String {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .map(|host| format!("DayNote ({host})"))
        .unwrap_or_else(|| "DayNote Desktop".to_string())
}

pub async fn exchange_desktop_code(
    client: &reqwest::Client,
    origin: &str,
    code: &str,
    code_verifier: &str,
    redirect_uri: &str,
    app_version: &str,
) -> Result<DesktopExchangeResponse, String> {
    let url = format!("{}/v1/auth/desktop/exchange", origin.trim_end_matches('/'));
    let payload = serde_json::json!({
        "code": code,
        "codeVerifier": code_verifier,
        "redirectUri": redirect_uri,
        "deviceName": current_device_name(),
        "platform": current_platform(),
        "appVersion": app_version,
    });
    let resp = client
        .post(&url)
        .json(&payload)
        .send()
        .await
        .map_err(|e| format!("{}: {e}", crate::i18n::pick("连接云端换取令牌失败", "Failed to exchange sign-in token with cloud")))?;
    if !resp.status().is_success() {
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        if let Some(super::errors::CloudGuard::DeletionPending { scheduled_at }) =
            super::errors::classify_response(status.as_u16(), &text)
        {
            return Err(match scheduled_at {
                Some(at) => if crate::i18n::is_en() {
                    format!("This account is in a deletion cooling-off period (scheduled for removal on {at}) and cannot sign in. Cancel deletion on the web first.")
                } else {
                    format!("该账号正处于注销冷静期（将于 {at} 清除），无法登录桌面端。请先在网页端撤销注销申请。")
                },
                None => crate::i18n::pick("该账号正处于注销冷静期，无法登录桌面端。请先在网页端撤销注销申请。", "This account is in a deletion cooling-off period and cannot sign in. Cancel deletion on the web first.").to_string(),
            });
        }
        return Err(format!("{} ({status}): {text}", crate::i18n::pick("登录授权校验失败", "Sign-in verification failed")));
    }
    resp.json::<DesktopExchangeResponse>()
        .await
        .map_err(|e| format!("{}: {e}", crate::i18n::pick("解析登录响应失败", "Failed to parse sign-in response")))
}

pub async fn refresh_session(
    client: &reqwest::Client,
    origin: &str,
    refresh_token: &str,
) -> Result<RefreshTokenResponse, String> {
    let url = format!("{}/v1/auth/refresh", origin.trim_end_matches('/'));
    let resp = client
        .post(&url)
        .json(&serde_json::json!({ "refreshToken": refresh_token }))
        .send()
        .await
        .map_err(|e| format!("{}: {e}", crate::i18n::pick("刷新令牌网络失败", "Network error while refreshing token")))?;
    if !resp.status().is_success() {
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        return Err(format!("HTTP_{}:{text}", status.as_u16()));
    }
    resp.json::<RefreshTokenResponse>()
        .await
        .map_err(|e| format!("{}: {e}", crate::i18n::pick("解析刷新令牌响应失败", "Failed to parse token refresh response")))
}

pub async fn fetch_me(
    client: &reqwest::Client,
    origin: &str,
    access_token: &str,
) -> Result<UserSummary, String> {
    let url = format!("{}/v1/me", origin.trim_end_matches('/'));
    let resp = client
        .get(&url)
        .bearer_auth(access_token)
        .send()
        .await
        .map_err(|e| format!("{}: {e}", crate::i18n::pick("获取用户信息失败", "Failed to fetch user profile")))?;
    if !resp.status().is_success() {
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        return Err(format!("HTTP_{}:{text}", status.as_u16()));
    }
    resp.json::<UserSummary>()
        .await
        .map_err(|e| format!("{}: {e}", crate::i18n::pick("解析用户信息失败", "Failed to parse user profile")))
}

pub async fn logout_session(
    client: &reqwest::Client,
    origin: &str,
    refresh_token: &str,
) {
    let url = format!("{}/v1/auth/logout", origin.trim_end_matches('/'));
    let _ = client
        .post(&url)
        .json(&serde_json::json!({ "refreshToken": refresh_token }))
        .send()
        .await;
}

pub async fn fetch_feature_flags(
    client: &reqwest::Client,
    origin: &str,
    access_token: &str,
    app_version: &str,
) -> Result<std::collections::HashMap<String, bool>, String> {
    let url = format!("{}/v1/flags", origin.trim_end_matches('/'));
    let resp = client
        .get(&url)
        .bearer_auth(access_token)
        .header("X-DayNote-Desktop-Version", app_version)
        .send()
        .await
        .map_err(|e| format!("{}: {e}", crate::i18n::pick("获取功能开关失败", "Failed to fetch feature flags")))?;
    if !resp.status().is_success() {
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        return Err(format!("HTTP_{}:{text}", status.as_u16()));
    }
    let parsed = resp
        .json::<FeatureFlagsResponse>()
        .await
        .map_err(|e| format!("{}: {e}", crate::i18n::pick("解析功能开关响应失败", "Failed to parse feature flags response")))?;
    Ok(parsed.flags)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_feature_flags_response() {
        let raw = r#"{"edition":"cn","flags":{"beta_editor":true,"legacy_ui":false}}"#;
        let parsed: FeatureFlagsResponse = serde_json::from_str(raw).unwrap();
        assert_eq!(parsed.edition.as_deref(), Some("cn"));
        assert_eq!(parsed.flags.get("beta_editor"), Some(&true));
        assert_eq!(parsed.flags.get("legacy_ui"), Some(&false));
    }

    #[test]
    fn parses_empty_feature_flags_response() {
        let raw = r#"{}"#;
        let parsed: FeatureFlagsResponse = serde_json::from_str(raw).unwrap();
        assert!(parsed.edition.is_none());
        assert!(parsed.flags.is_empty());
    }
}
