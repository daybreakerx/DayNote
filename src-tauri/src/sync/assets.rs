use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::time::Duration;

pub use daynote_core::{extract_markdown_image_refs, normalize_asset_ref};
use daynote_core::sha256_hex;
use serde::Deserialize;

use crate::runtime_env::atomic_write_bytes;

use super::state::{SyncStateFile, SyncedAssetEntry};

pub const MAX_CLOUD_ASSET_BYTES: usize = 5 * 1024 * 1024;
const ASSET_CACHE_TTL_SECS: i64 = 7 * 24 * 60 * 60;
const ASSET_MAX_ATTEMPTS: usize = 3;
const ASSET_RETRY_BACKOFF: [Duration; 2] = [Duration::from_secs(1), Duration::from_secs(2)];

fn is_asset_cache_fresh(entry: &SyncedAssetEntry, now_secs: i64) -> bool {
    entry.remote_ready
        && entry
            .verified_at
            .is_some_and(|ts| now_secs.saturating_sub(ts) < ASSET_CACHE_TTL_SECS)
}

fn retry_backoff_for_attempt_in(attempt: usize, backoff: &[Duration]) -> Option<Duration> {
    backoff.get(attempt).copied()
}

#[cfg(test)]
fn retry_backoff_for_attempt(attempt: usize) -> Option<Duration> {
    retry_backoff_for_attempt_in(attempt, &ASSET_RETRY_BACKOFF)
}

fn is_retryable_http_status(status: u16) -> bool {
    status == 429 || (500..=599).contains(&status)
}

fn is_retryable_asset_api_error(status: u16, body: &str) -> bool {
    is_retryable_http_status(status)
        || (status == 409 && body.contains("ASSET_GC_IN_PROGRESS"))
}

/// R2 / object-storage signed URLs may return 403 when a presigned URL expires;
/// retrying re-fetches a fresh signed URL from the API server.
fn is_retryable_signed_storage_status(status: u16) -> bool {
    status == 403 || is_retryable_http_status(status)
}

fn format_api_http_error(status: u16, text: &str) -> String {
    format!("HTTP_{status}:{text}")
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteAssetRef {
    pub ref_path: String,
    pub sha256: String,
    pub mime_type: String,
    #[allow(dead_code)]
    pub size_bytes: i64,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PresignUploadResponse {
    exists: bool,
    upload_id: Option<String>,
    upload_url: Option<String>,
}

#[derive(Debug, Deserialize)]
struct StagingPutResponse {
    receipt: Option<serde_json::Value>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DownloadUrlResponse {
    download_url: String,
}

fn mime_for_cloud_asset_path(rel_path: &str) -> Option<&'static str> {
    let ext = Path::new(rel_path)
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())?;
    match ext.as_str() {
        "png" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        "webp" => Some("image/webp"),
        "gif" => Some("image/gif"),
        _ => None, // SVG / BMP / unknown are kept local-only
    }
}

fn ext_for_mime(mime: &str) -> &'static str {
    match mime.trim().to_ascii_lowercase().as_str() {
        "image/png" => "png",
        "image/jpeg" | "image/jpg" => "jpg",
        "image/webp" => "webp",
        "image/gif" => "gif",
        _ => "webp",
    }
}

/// Ensures all remote `assetRefs` for a pulled note exist locally.
/// If a local file already exists at `refPath` with a DIFFERENT SHA-256,
/// writes to `assets/<stem>-<sha8>.<ext>` instead of overwriting and returns
/// a map of `original_ref_path -> rewritten_ref_path`.
pub async fn download_missing_assets(
    client: &reqwest::Client,
    origin: &str,
    access_token: &str,
    notes_dir: &Path,
    asset_refs: &[RemoteAssetRef],
    sync_state: &mut SyncStateFile,
) -> Result<HashMap<String, String>, String> {
    let mut rewrites = HashMap::new();
    let assets_dir = notes_dir.join("assets");

    for asset in asset_refs {
        let Some(norm_ref) = normalize_asset_ref(&asset.ref_path) else {
            continue;
        };
        let target_path = notes_dir.join(&norm_ref);
        let mut final_ref = norm_ref.clone();

        if target_path.is_file() {
            if let Ok(existing_bytes) = fs::read(&target_path) {
                let existing_hash = sha256_hex(&existing_bytes);
                if existing_hash == asset.sha256 {
                    sync_state.assets.insert(
                        norm_ref,
                        SyncedAssetEntry {
                            sha256: asset.sha256.clone(),
                            remote_ready: true,
                            verified_at: Some(chrono::Utc::now().timestamp()),
                        },
                    );
                    continue;
                }
                // Same path, different hash: NEVER overwrite local file -> write assets/<stem>-<sha8>.<ext>
                let stem = Path::new(&norm_ref)
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("img");
                let ext = Path::new(&norm_ref)
                    .extension()
                    .and_then(|s| s.to_str())
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| ext_for_mime(&asset.mime_type));
                let sha8 = &asset.sha256[..asset.sha256.len().min(8)];
                final_ref = format!("assets/{stem}-{sha8}.{ext}");
                rewrites.insert(asset.ref_path.clone(), final_ref.clone());
            }
        }

        let final_path = notes_dir.join(&final_ref);
        if final_path.is_file() {
            if let Ok(existing_bytes) = fs::read(&final_path) {
                if sha256_hex(&existing_bytes) == asset.sha256 {
                    sync_state.assets.insert(
                        final_ref,
                        SyncedAssetEntry {
                            sha256: asset.sha256.clone(),
                            remote_ready: true,
                            verified_at: Some(chrono::Utc::now().timestamp()),
                        },
                    );
                    continue;
                }
            }
        }

        let Some(bytes) =
            download_single_asset_with_retry(client, origin, access_token, &asset.sha256).await?
        else {
            // 404 on remote asset: immediately evict stale remote_ready cache entries so
            // subsequent sync cycles can self-heal / re-upload if needed.
            sync_state.assets.remove(&final_ref);
            sync_state.assets.remove(&norm_ref);
            sync_state
                .assets
                .retain(|_, entry| entry.sha256 != asset.sha256);
            continue;
        };

        let _ = fs::create_dir_all(&assets_dir);
        atomic_write_bytes(&final_path, &bytes)?;
        sync_state.assets.insert(
            final_ref,
            SyncedAssetEntry {
                sha256: asset.sha256.clone(),
                remote_ready: true,
                verified_at: Some(chrono::Utc::now().timestamp()),
            },
        );
    }

    Ok(rewrites)
}

async fn download_single_asset_with_retry(
    client: &reqwest::Client,
    origin: &str,
    access_token: &str,
    sha256: &str,
) -> Result<Option<Vec<u8>>, String> {
    download_single_asset_with_backoff(client, origin, access_token, sha256, &ASSET_RETRY_BACKOFF)
        .await
}

async fn download_single_asset_with_backoff(
    client: &reqwest::Client,
    origin: &str,
    access_token: &str,
    sha256: &str,
    backoff: &[Duration],
) -> Result<Option<Vec<u8>>, String> {
    let url = format!(
        "{}/v1/assets/by-hash/{sha256}",
        origin.trim_end_matches('/')
    );

    for attempt in 0..ASSET_MAX_ATTEMPTS {
        let resp = match client.get(&url).bearer_auth(access_token).send().await {
            Ok(resp) => resp,
            Err(e) => {
                if let Some(delay) = retry_backoff_for_attempt_in(attempt, backoff) {
                    tokio::time::sleep(delay).await;
                    continue;
                }
                return Err(format!(
                    "{}: {e}",
                    crate::i18n::pick("获取图片下载链接失败", "Failed to fetch image download URL")
                ));
            }
        };

        let status = resp.status();
        let code = status.as_u16();
        if code == 404 {
            return Ok(None);
        }
        if code == 401 || code == 403 {
            let text = resp.text().await.unwrap_or_default();
            return Err(format_api_http_error(code, &text));
        }
        if !status.is_success() {
            let text = resp.text().await.unwrap_or_default();
            if is_retryable_http_status(code) {
                if let Some(delay) = retry_backoff_for_attempt_in(attempt, backoff) {
                    tokio::time::sleep(delay).await;
                    continue;
                }
            }
            return Err(format_api_http_error(code, &text));
        }

        let info: DownloadUrlResponse = match resp.json().await {
            Ok(info) => info,
            Err(e) => {
                if let Some(delay) = retry_backoff_for_attempt_in(attempt, backoff) {
                    tokio::time::sleep(delay).await;
                    continue;
                }
                return Err(format!(
                    "{}: {e}",
                    crate::i18n::pick("解析图片下载链接失败", "Failed to parse image download URL")
                ));
            }
        };

        let dl_resp = match client.get(&info.download_url).send().await {
            Ok(resp) => resp,
            Err(e) => {
                if let Some(delay) = retry_backoff_for_attempt_in(attempt, backoff) {
                    tokio::time::sleep(delay).await;
                    continue;
                }
                return Err(format!(
                    "{}: {e}",
                    crate::i18n::pick("下载图片失败", "Failed to download image")
                ));
            }
        };

        let dl_status = dl_resp.status();
        let dl_code = dl_status.as_u16();
        if dl_code == 404 {
            return Ok(None);
        }
        if !dl_status.is_success() {
            let text = dl_resp.text().await.unwrap_or_default();
            if is_retryable_signed_storage_status(dl_code) {
                if let Some(delay) = retry_backoff_for_attempt_in(attempt, backoff) {
                    tokio::time::sleep(delay).await;
                    continue;
                }
            }
            return Err(format!(
                "{} ({dl_status}): {text}",
                crate::i18n::pick("下载图片失败", "Failed to download image")
            ));
        }

        match dl_resp.bytes().await {
            Ok(bytes) => return Ok(Some(bytes.to_vec())),
            Err(e) => {
                if let Some(delay) = retry_backoff_for_attempt_in(attempt, backoff) {
                    tokio::time::sleep(delay).await;
                    continue;
                }
                return Err(format!(
                    "{}: {e}",
                    crate::i18n::pick("读取下载图片字节失败", "Failed to read downloaded image bytes")
                ));
            }
        }
    }

    Err(crate::i18n::pick("下载图片失败", "Failed to download image").to_string())
}

/// Uploads any local images referenced by `content` that are not yet confirmed on cloud,
/// returning `assetHints: { refPath -> sha256 }` for `sync/push`.
/// Skips SVG and images larger than 5 MB.
pub async fn upload_referenced_assets(
    client: &reqwest::Client,
    origin: &str,
    access_token: &str,
    notes_dir: &Path,
    content: &str,
    sync_state: &mut SyncStateFile,
) -> Result<HashMap<String, String>, String> {
    let mut hints = HashMap::new();
    let refs = extract_markdown_image_refs(content);

    let now_secs = chrono::Utc::now().timestamp();
    for rel_path in refs {
        let Some(mime_type) = mime_for_cloud_asset_path(&rel_path) else {
            continue;
        };
        let full_path = notes_dir.join(&rel_path);
        let Ok(meta) = fs::metadata(&full_path) else {
            continue;
        };
        if !meta.is_file() || meta.len() == 0 || meta.len() > MAX_CLOUD_ASSET_BYTES as u64 {
            continue;
        }
        let Ok(bytes) = fs::read(&full_path) else {
            continue;
        };
        if bytes.is_empty() || bytes.len() > MAX_CLOUD_ASSET_BYTES {
            continue;
        }
        let digest = sha256_hex(&bytes);

        if let Some(cached) = sync_state.assets.get(&rel_path) {
            if cached.sha256 == digest && is_asset_cache_fresh(cached, now_secs) {
                hints.insert(rel_path, digest);
                continue;
            }
        }

        let file_name = Path::new(&rel_path)
            .file_name()
            .and_then(|s| s.to_str())
            .map(|s| s.to_string());

        upload_single_asset_with_retry(
            client,
            origin,
            access_token,
            &digest,
            file_name.as_deref(),
            mime_type,
            &bytes,
        )
        .await?;

        sync_state.assets.insert(
            rel_path.clone(),
            SyncedAssetEntry {
                sha256: digest.clone(),
                remote_ready: true,
                verified_at: Some(chrono::Utc::now().timestamp()),
            },
        );
        hints.insert(rel_path, digest);
    }

    Ok(hints)
}

async fn upload_single_asset_with_retry(
    client: &reqwest::Client,
    origin: &str,
    access_token: &str,
    digest: &str,
    file_name: Option<&str>,
    mime_type: &str,
    bytes: &[u8],
) -> Result<(), String> {
    upload_single_asset_with_backoff(
        client,
        origin,
        access_token,
        digest,
        file_name,
        mime_type,
        bytes,
        &ASSET_RETRY_BACKOFF,
    )
    .await
}

async fn upload_single_asset_with_backoff(
    client: &reqwest::Client,
    origin: &str,
    access_token: &str,
    digest: &str,
    file_name: Option<&str>,
    mime_type: &str,
    bytes: &[u8],
    backoff: &[Duration],
) -> Result<(), String> {
    let presign_url = format!("{}/v1/assets/presign-upload", origin.trim_end_matches('/'));
    let mut pending_upload: Option<(String, String)> = None;
    let mut confirmed_upload_id: Option<String> = None;
    let mut upload_receipt: Option<serde_json::Value> = None;

    for attempt in 0..ASSET_MAX_ATTEMPTS {
        if pending_upload.is_none() {
            let presign_resp = match client
                .post(&presign_url)
                .bearer_auth(access_token)
                .json(&serde_json::json!({
                    "sha256": digest,
                    "fileName": file_name,
                    "mimeType": mime_type,
                    "sizeBytes": bytes.len(),
                }))
                .send()
                .await
            {
                Ok(resp) => resp,
                Err(e) => {
                    if let Some(delay) = retry_backoff_for_attempt_in(attempt, backoff) {
                        tokio::time::sleep(delay).await;
                        continue;
                    }
                    return Err(format!(
                        "{}: {e}",
                        crate::i18n::pick("申请图片上传失败", "Failed to request image upload")
                    ));
                }
            };

            let status = presign_resp.status();
            let code = status.as_u16();
            if code == 401 || code == 403 {
                let text = presign_resp.text().await.unwrap_or_default();
                return Err(format_api_http_error(code, &text));
            }
            if !status.is_success() {
                let text = presign_resp.text().await.unwrap_or_default();
                if is_retryable_asset_api_error(code, &text) {
                    if let Some(delay) = retry_backoff_for_attempt_in(attempt, backoff) {
                        tokio::time::sleep(delay).await;
                        continue;
                    }
                }
                return Err(format!(
                    "{} ({status}): {text}",
                    crate::i18n::pick("申请图片上传失败", "Failed to request image upload")
                ));
            }

            let presign: PresignUploadResponse = match presign_resp.json().await {
                Ok(parsed) => parsed,
                Err(e) => {
                    if let Some(delay) = retry_backoff_for_attempt_in(attempt, backoff) {
                        tokio::time::sleep(delay).await;
                        continue;
                    }
                    return Err(format!(
                        "{}: {e}",
                        crate::i18n::pick("解析上传响应失败", "Failed to parse upload response")
                    ));
                }
            };

            if presign.exists {
                return Ok(());
            }

            let (Some(upload_id), Some(upload_url)) = (presign.upload_id, presign.upload_url)
            else {
                return Err(
                    crate::i18n::pick("服务端未返回上传地址", "Server did not return an upload URL")
                        .to_string(),
                );
            };
            pending_upload = Some((upload_id, upload_url));
        }

        let (upload_id, upload_url) = pending_upload.as_ref().expect("pending upload initialized");
        let put_resp = match client
            .put(upload_url)
            .header("Content-Type", mime_type)
            .body(bytes.to_vec())
            .send()
            .await
        {
            Ok(resp) => resp,
            Err(e) => {
                if let Some(delay) = retry_backoff_for_attempt_in(attempt, backoff) {
                    tokio::time::sleep(delay).await;
                    continue;
                }
                return Err(format!(
                    "{}: {e}",
                    crate::i18n::pick(
                        "上传图片到资产网关失败",
                        "Failed to upload image to asset gateway"
                    )
                ));
            }
        };

        let put_status = put_resp.status();
        let put_code = put_status.as_u16();
        if put_status.is_success() {
            let put_body = put_resp.text().await.unwrap_or_default();
            upload_receipt = serde_json::from_str::<StagingPutResponse>(&put_body)
                .ok()
                .and_then(|parsed| parsed.receipt)
                .filter(|v| v.is_object());
            confirmed_upload_id = Some(upload_id.clone());
            break;
        }
        let text = put_resp.text().await.unwrap_or_default();
        if is_retryable_signed_storage_status(put_code) {
            if put_code == 403 {
                // Signed upload URL expired; request a fresh presign URL on next attempt.
                pending_upload = None;
            }
            if let Some(delay) = retry_backoff_for_attempt_in(attempt, backoff) {
                tokio::time::sleep(delay).await;
                continue;
            }
        }
        return Err(format!(
            "{} ({put_status}): {text}",
            crate::i18n::pick("上传图片失败", "Failed to upload image")
        ));
    }

    let Some(upload_id) = confirmed_upload_id else {
        return Err(crate::i18n::pick("上传图片失败", "Failed to upload image").to_string());
    };

    let confirm_url = format!(
        "{}/v1/assets/{upload_id}/confirm",
        origin.trim_end_matches('/')
    );
    for attempt in 0..ASSET_MAX_ATTEMPTS {
        let mut confirm_req = client.post(&confirm_url).bearer_auth(access_token);
        if let Some(receipt) = upload_receipt.as_ref() {
            confirm_req = confirm_req.json(&serde_json::json!({ "receipt": receipt }));
        }
        let confirm_resp = match confirm_req.send().await {
            Ok(resp) => resp,
            Err(e) => {
                if let Some(delay) = retry_backoff_for_attempt_in(attempt, backoff) {
                    tokio::time::sleep(delay).await;
                    continue;
                }
                return Err(format!(
                    "{}: {e}",
                    crate::i18n::pick("确认图片上传失败", "Failed to confirm image upload")
                ));
            }
        };

        let status = confirm_resp.status();
        let code = status.as_u16();
        if code == 401 || code == 403 {
            let text = confirm_resp.text().await.unwrap_or_default();
            return Err(format_api_http_error(code, &text));
        }
        if status.is_success() {
            return Ok(());
        }
        let text = confirm_resp.text().await.unwrap_or_default();
        if is_retryable_asset_api_error(code, &text) {
            if let Some(delay) = retry_backoff_for_attempt_in(attempt, backoff) {
                tokio::time::sleep(delay).await;
                continue;
            }
        }
        return Err(format!(
            "{} ({status}): {text}",
            crate::i18n::pick("确认图片上传失败", "Failed to confirm image upload")
        ));
    }

    Err(crate::i18n::pick("确认图片上传失败", "Failed to confirm image upload").to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retryable_http_status_matches_transient_codes_only() {
        assert!(is_retryable_http_status(429));
        assert!(is_retryable_http_status(500));
        assert!(is_retryable_http_status(502));
        assert!(is_retryable_http_status(503));
        assert!(is_retryable_http_status(504));
        assert!(is_retryable_http_status(599));

        assert!(!is_retryable_http_status(200));
        assert!(!is_retryable_http_status(400));
        assert!(!is_retryable_http_status(401));
        assert!(!is_retryable_http_status(403));
        assert!(!is_retryable_http_status(404));
        assert!(!is_retryable_http_status(413));
    }

    #[test]
    fn signed_storage_status_allows_403_refresh_but_not_400_or_413() {
        assert!(is_retryable_signed_storage_status(403));
        assert!(is_retryable_signed_storage_status(429));
        assert!(is_retryable_signed_storage_status(502));

        assert!(!is_retryable_signed_storage_status(400));
        assert!(!is_retryable_signed_storage_status(401));
        assert!(!is_retryable_signed_storage_status(404));
        assert!(!is_retryable_signed_storage_status(413));
    }

    #[test]
    fn retry_backoff_schedule_has_two_retries_then_stops() {
        assert_eq!(retry_backoff_for_attempt(0), Some(Duration::from_secs(1)));
        assert_eq!(retry_backoff_for_attempt(1), Some(Duration::from_secs(2)));
        assert_eq!(retry_backoff_for_attempt(2), None);
        assert_eq!(retry_backoff_for_attempt(3), None);
    }

    #[test]
    fn api_http_error_preserves_http_prefix_for_auth_and_guards() {
        let err_401 = format_api_http_error(401, r#"{"error":{"code":"TOKEN_INVALID"}}"#);
        assert!(err_401.starts_with("HTTP_401:"));

        let err_403 = format_api_http_error(
            403,
            r#"{"error":{"code":"STORAGE_QUOTA_EXCEEDED"}}"#,
        );
        assert!(err_403.starts_with("HTTP_403:"));
    }

    async fn spawn_mock_http_server(
        responses: Vec<(&'static str, String)>,
    ) -> (
        String,
        std::sync::Arc<std::sync::Mutex<Vec<String>>>,
        tokio::task::JoinHandle<()>,
    ) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let seen_clone = std::sync::Arc::clone(&seen);

        let handle = tokio::spawn(async move {
            for (status_line, body) in responses {
                let Ok((mut socket, _)) = listener.accept().await else {
                    break;
                };
                let mut buf = [0u8; 4096];
                let n = socket.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let first_line = req.lines().next().unwrap_or_default().to_string();
                seen_clone.lock().unwrap().push(first_line);

                let resp = format!(
                    "HTTP/1.1 {status_line}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = socket.write_all(resp.as_bytes()).await;
                let _ = socket.shutdown().await;
            }
        });

        (format!("http://{addr}"), seen, handle)
    }

    #[tokio::test]
    async fn download_by_hash_403_fails_fast_with_http_prefix_and_no_retry() {
        let body = r#"{"error":{"code":"ACCOUNT_DELETION_PENDING"}}"#.to_string();
        let (origin, seen, server) = spawn_mock_http_server(vec![("403 Forbidden", body)]).await;
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let fast_backoff = [Duration::from_millis(1), Duration::from_millis(1)];

        let err = download_single_asset_with_backoff(&client, &origin, "tok", "abc", &fast_backoff)
            .await
            .unwrap_err();
        server.await.unwrap();

        assert!(err.starts_with("HTTP_403:"));
        assert_eq!(seen.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn download_signed_url_403_refreshes_by_hash_and_succeeds() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let seen_clone = std::sync::Arc::clone(&seen);
        let origin_for_srv = origin.clone();

        let server = tokio::spawn(async move {
            let responses = vec![
                (
                    "200 OK",
                    format!(r#"{{"downloadUrl":"{origin_for_srv}/r2/expired"}}"#),
                ),
                ("403 Forbidden", "Signature expired".to_string()),
                (
                    "200 OK",
                    format!(r#"{{"downloadUrl":"{origin_for_srv}/r2/fresh"}}"#),
                ),
                ("200 OK", "PNGDATA".to_string()),
            ];
            for (status_line, body) in responses {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut buf = [0u8; 4096];
                let n = socket.read(&mut buf).await.unwrap_or(0);
                let first_line = String::from_utf8_lossy(&buf[..n])
                    .lines()
                    .next()
                    .unwrap_or_default()
                    .to_string();
                seen_clone.lock().unwrap().push(first_line);
                let resp = format!(
                    "HTTP/1.1 {status_line}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = socket.write_all(resp.as_bytes()).await;
                let _ = socket.shutdown().await;
            }
        });

        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let fast_backoff = [Duration::from_millis(1), Duration::from_millis(1)];
        let bytes = download_single_asset_with_backoff(&client, &origin, "tok", "abc", &fast_backoff)
            .await
            .unwrap();
        server.await.unwrap();

        assert_eq!(bytes.as_deref(), Some(b"PNGDATA".as_slice()));
        let reqs = seen.lock().unwrap();
        assert_eq!(reqs.len(), 4);
        assert!(reqs[0].starts_with("GET /v1/assets/by-hash/abc "));
        assert!(reqs[1].starts_with("GET /r2/expired "));
        assert!(reqs[2].starts_with("GET /v1/assets/by-hash/abc "));
        assert!(reqs[3].starts_with("GET /r2/fresh "));
    }

    #[tokio::test]
    async fn upload_put_403_re_presigns_and_confirm_403_fails_fast() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let seen_clone = std::sync::Arc::clone(&seen);
        let origin_for_srv = origin.clone();

        let server = tokio::spawn(async move {
            let responses = vec![
                (
                    "200 OK",
                    format!(r#"{{"exists":false,"uploadId":"up1","uploadUrl":"{origin_for_srv}/put/1"}}"#),
                ),
                ("403 Forbidden", "Expired presigned PUT".to_string()),
                (
                    "200 OK",
                    format!(r#"{{"exists":false,"uploadId":"up2","uploadUrl":"{origin_for_srv}/put/2"}}"#),
                ),
                ("200 OK", String::new()),
                (
                    "403 Forbidden",
                    r#"{"error":{"code":"STORAGE_QUOTA_EXCEEDED"}}"#.to_string(),
                ),
            ];
            for (status_line, body) in responses {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut buf = [0u8; 4096];
                let n = socket.read(&mut buf).await.unwrap_or(0);
                let first_line = String::from_utf8_lossy(&buf[..n])
                    .lines()
                    .next()
                    .unwrap_or_default()
                    .to_string();
                seen_clone.lock().unwrap().push(first_line);
                let resp = format!(
                    "HTTP/1.1 {status_line}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = socket.write_all(resp.as_bytes()).await;
                let _ = socket.shutdown().await;
            }
        });

        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let fast_backoff = [Duration::from_millis(1), Duration::from_millis(1)];
        let err = upload_single_asset_with_backoff(
            &client,
            &origin,
            "tok",
            "deadbeef",
            Some("a.png"),
            "image/png",
            b"img",
            &fast_backoff,
        )
        .await
        .unwrap_err();
        server.await.unwrap();

        assert!(err.starts_with("HTTP_403:"));
        assert!(err.contains("STORAGE_QUOTA_EXCEEDED"));
        let reqs = seen.lock().unwrap();
        assert_eq!(reqs.len(), 5);
        assert!(reqs[0].starts_with("POST /v1/assets/presign-upload "));
        assert!(reqs[1].starts_with("PUT /put/1 "));
        assert!(reqs[2].starts_with("POST /v1/assets/presign-upload "));
        assert!(reqs[3].starts_with("PUT /put/2 "));
        assert!(reqs[4].starts_with("POST /v1/assets/up2/confirm "));
    }

    #[tokio::test]
    async fn upload_forwards_edge_receipt_and_retries_gc_in_progress_409() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let captured = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let captured_clone = std::sync::Arc::clone(&captured);
        let origin_for_srv = origin.clone();

        let server = tokio::spawn(async move {
            let responses = vec![
                (
                    "409 Conflict",
                    r#"{"error":{"code":"ASSET_GC_IN_PROGRESS"}}"#.to_string(),
                ),
                (
                    "200 OK",
                    format!(
                        r#"{{"exists":false,"uploadId":"up-rcpt","uploadUrl":"{origin_for_srv}/put/rcpt"}}"#
                    ),
                ),
                (
                    "200 OK",
                    r#"{"ok":true,"key":"staging/u/up-rcpt","sizeBytes":3,"receipt":{"v":1,"uploadId":"up-rcpt","sig":"abc"}}"#
                        .to_string(),
                ),
                (
                    "409 Conflict",
                    r#"{"error":{"code":"ASSET_GC_IN_PROGRESS"}}"#.to_string(),
                ),
                (
                    "200 OK",
                    r#"{"asset":{"id":"up-rcpt","status":"ready"}}"#.to_string(),
                ),
            ];
            for (status_line, body) in responses {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut buf = [0u8; 4096];
                let n = socket.read(&mut buf).await.unwrap_or(0);
                captured_clone
                    .lock()
                    .unwrap()
                    .push(String::from_utf8_lossy(&buf[..n]).to_string());
                let resp = format!(
                    "HTTP/1.1 {status_line}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = socket.write_all(resp.as_bytes()).await;
                let _ = socket.shutdown().await;
            }
        });

        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let fast_backoff = [Duration::from_millis(1), Duration::from_millis(1)];
        upload_single_asset_with_backoff(
            &client,
            &origin,
            "tok",
            "deadbeef",
            Some("a.png"),
            "image/png",
            b"img",
            &fast_backoff,
        )
        .await
        .unwrap();
        server.await.unwrap();

        let reqs = captured.lock().unwrap();
        assert_eq!(reqs.len(), 5);
        assert!(reqs[0].starts_with("POST /v1/assets/presign-upload "));
        assert!(reqs[1].starts_with("POST /v1/assets/presign-upload "));
        assert!(reqs[2].starts_with("PUT /put/rcpt "));
        assert!(reqs[3].starts_with("POST /v1/assets/up-rcpt/confirm "));
        assert!(reqs[3].contains(r#""receipt":{"sig":"abc","uploadId":"up-rcpt","v":1}"#));
        assert!(reqs[4].starts_with("POST /v1/assets/up-rcpt/confirm "));
        assert!(reqs[4].contains(r#""receipt":{"sig":"abc","uploadId":"up-rcpt","v":1}"#));
    }

    #[test]
    fn asset_cache_ttl_expires_after_seven_days_or_missing_verified_at() {
        let now = 1_800_000_000i64;
        let fresh = SyncedAssetEntry {
            sha256: "abc".to_string(),
            remote_ready: true,
            verified_at: Some(now - 60),
        };
        assert!(is_asset_cache_fresh(&fresh, now));

        let stale = SyncedAssetEntry {
            sha256: "abc".to_string(),
            remote_ready: true,
            verified_at: Some(now - ASSET_CACHE_TTL_SECS - 1),
        };
        assert!(!is_asset_cache_fresh(&stale, now));

        let legacy_no_ts = SyncedAssetEntry {
            sha256: "abc".to_string(),
            remote_ready: true,
            verified_at: None,
        };
        assert!(!is_asset_cache_fresh(&legacy_no_ts, now));
    }

    #[tokio::test]
    async fn download_404_evicts_stale_remote_ready_cache_entry() {
        let dir = std::env::temp_dir().join(format!(
            "daynote-asset-404-evict-{}",
            uuid::Uuid::new_v4().simple()
        ));
        fs::create_dir_all(&dir).unwrap();

        let (origin, _seen, server) =
            spawn_mock_http_server(vec![("404 Not Found", String::new())]).await;
        let client = reqwest::Client::builder().no_proxy().build().unwrap();

        let mut sync_state = SyncStateFile::new("acct-1".to_string(), "dev-1".to_string());
        sync_state.assets.insert(
            "assets/gone.png".to_string(),
            SyncedAssetEntry {
                sha256: "deadbeef".to_string(),
                remote_ready: true,
                verified_at: Some(chrono::Utc::now().timestamp()),
            },
        );

        let refs = vec![RemoteAssetRef {
            ref_path: "assets/gone.png".to_string(),
            sha256: "deadbeef".to_string(),
            mime_type: "image/png".to_string(),
            size_bytes: 100,
        }];

        download_missing_assets(&client, &origin, "tok", &dir, &refs, &mut sync_state)
            .await
            .unwrap();
        server.await.unwrap();

        assert!(
            !sync_state.assets.contains_key("assets/gone.png"),
            "404 should evict stale remote_ready cache"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn upload_skips_assets_exceeding_max_cloud_asset_bytes_precheck() {
        let dir = std::env::temp_dir().join(format!(
            "daynote-asset-size-precheck-{}",
            uuid::Uuid::new_v4().simple()
        ));
        let assets_dir = dir.join("assets");
        fs::create_dir_all(&assets_dir).unwrap();
        // Create a file strictly larger than 5MB (MAX_CLOUD_ASSET_BYTES)
        let big_file = assets_dir.join("huge.png");
        let f = fs::File::create(&big_file).unwrap();
        f.set_len((MAX_CLOUD_ASSET_BYTES + 1) as u64).unwrap();
        drop(f);

        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let mut sync_state = SyncStateFile::new("acct-1".to_string(), "dev-1".to_string());
        // Unreachable origin: if size precheck fails to skip, this would error trying to connect
        let hints = upload_referenced_assets(
            &client,
            "http://127.0.0.1:1",
            "tok",
            &dir,
            "![huge](assets/huge.png)",
            &mut sync_state,
        )
        .await
        .unwrap();

        assert!(hints.is_empty());
        let _ = fs::remove_dir_all(&dir);
    }
}
