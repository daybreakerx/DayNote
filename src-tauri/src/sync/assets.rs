use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;

use daynote_core::sha256_hex;
use serde::Deserialize;

use super::state::{atomic_write_file, SyncStateFile, SyncedAssetEntry};

pub const MAX_CLOUD_ASSET_BYTES: usize = 5 * 1024 * 1024;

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
#[serde(rename_all = "camelCase")]
struct DownloadUrlResponse {
    download_url: String,
}

/// Normalizes a Markdown image reference path (stripping Obsidian `|size` suffix,
/// leading `./`, backslashes, and resolving bare filenames into `assets/`).
pub fn normalize_asset_ref(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("data:")
        || lower.starts_with("file:")
    {
        return None;
    }
    let without_pipe = trimmed.split('|').next().unwrap_or(trimmed).trim();
    let without_angle = without_pipe
        .strip_prefix('<')
        .and_then(|s| s.strip_suffix('>'))
        .unwrap_or(without_pipe);
    let cleaned = without_angle.replace('\\', "/");
    let stripped = cleaned.strip_prefix("./").unwrap_or(&cleaned);
    if stripped.is_empty()
        || stripped.starts_with('/')
        || stripped.contains("..")
        || stripped.contains(':')
    {
        return None;
    }
    // Skip SVG (local-only, strictly excluded from cloud sync)
    if stripped.to_ascii_lowercase().ends_with(".svg") {
        return None;
    }
    if !stripped.contains('/') {
        Some(format!("assets/{stripped}"))
    } else {
        Some(stripped.to_string())
    }
}

/// Extracts local syncable image reference paths from Markdown content:
/// supports standard `![alt](path)` and Obsidian `![[path|size]]`.
pub fn extract_markdown_image_refs(content: &str) -> Vec<String> {
    let mut refs = Vec::new();
    let mut seen = HashSet::new();
    let bytes = content.as_bytes();
    let mut i = 0usize;

    while i < bytes.len() {
        if bytes[i] == b'!' && i + 2 < bytes.len() && bytes[i + 1] == b'[' && bytes[i + 2] == b'[' {
            // Obsidian ![[target|size]]
            if let Some(end_rel) = content[i + 3..].find("]]") {
                let inner = &content[i + 3..i + 3 + end_rel];
                if let Some(norm) = normalize_asset_ref(inner) {
                    if seen.insert(norm.clone()) {
                        refs.push(norm);
                    }
                }
                i = i + 3 + end_rel + 2;
                continue;
            }
        } else if bytes[i] == b'!' && i + 1 < bytes.len() && bytes[i + 1] == b'[' {
            // Standard ![alt](target "title")
            if let Some(close_bracket) = content[i + 2..].find("](") {
                let target_start = i + 2 + close_bracket + 2;
                if let Some(close_paren) = content[target_start..].find(')') {
                    let raw_target = content[target_start..target_start + close_paren].trim();
                    // Strip optional title after whitespace unless wrapped in <...>
                    let path_part = if raw_target.starts_with('<') {
                        raw_target
                            .find('>')
                            .map(|idx| &raw_target[..=idx])
                            .unwrap_or(raw_target)
                    } else {
                        raw_target.split_whitespace().next().unwrap_or(raw_target)
                    };
                    if let Some(norm) = normalize_asset_ref(path_part) {
                        if seen.insert(norm.clone()) {
                            refs.push(norm);
                        }
                    }
                    i = target_start + close_paren + 1;
                    continue;
                }
            }
        }
        i += 1;
    }

    refs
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
                        },
                    );
                    continue;
                }
            }
        }

        let url = format!(
            "{}/v1/assets/by-hash/{}",
            origin.trim_end_matches('/'),
            asset.sha256
        );
        let resp = client
            .get(&url)
            .bearer_auth(access_token)
            .send()
            .await
            .map_err(|e| format!("{}: {e}", crate::i18n::pick("获取图片下载链接失败", "Failed to fetch image download URL")))?;
        if resp.status().as_u16() == 404 {
            continue;
        }
        if !resp.status().is_success() {
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            return Err(format!("HTTP_{}:{text}", status.as_u16()));
        }
        let info: DownloadUrlResponse = resp
            .json()
            .await
            .map_err(|e| format!("{}: {e}", crate::i18n::pick("解析图片下载链接失败", "Failed to parse image download URL")))?;

        let dl_resp = client
            .get(&info.download_url)
            .send()
            .await
            .map_err(|e| format!("{}: {e}", crate::i18n::pick("下载图片失败", "Failed to download image")))?;
        if dl_resp.status().as_u16() == 404 {
            continue;
        }
        if !dl_resp.status().is_success() {
            let status = dl_resp.status();
            let text = dl_resp.text().await.unwrap_or_default();
            return Err(format!("{} ({status}): {text}", crate::i18n::pick("下载图片失败", "Failed to download image")));
        }
        let bytes = dl_resp
            .bytes()
            .await
            .map_err(|e| format!("{}: {e}", crate::i18n::pick("读取下载图片字节失败", "Failed to read downloaded image bytes")))?;

        let _ = fs::create_dir_all(&assets_dir);
        atomic_write_file(&final_path, &bytes)?;
        sync_state.assets.insert(
            final_ref,
            SyncedAssetEntry {
                sha256: asset.sha256.clone(),
                remote_ready: true,
            },
        );
    }

    Ok(rewrites)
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

    for rel_path in refs {
        let Some(mime_type) = mime_for_cloud_asset_path(&rel_path) else {
            continue;
        };
        let full_path = notes_dir.join(&rel_path);
        if !full_path.is_file() {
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
            if cached.sha256 == digest && cached.remote_ready {
                hints.insert(rel_path, digest);
                continue;
            }
        }

        let file_name = Path::new(&rel_path)
            .file_name()
            .and_then(|s| s.to_str())
            .map(|s| s.to_string());

        let presign_url = format!("{}/v1/assets/presign-upload", origin.trim_end_matches('/'));
        let presign_resp = client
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
            .map_err(|e| format!("{}: {e}", crate::i18n::pick("申请图片上传失败", "Failed to request image upload")))?;

        if presign_resp.status().as_u16() == 401 || presign_resp.status().as_u16() == 403 {
            let code = presign_resp.status().as_u16();
            let text = presign_resp.text().await.unwrap_or_default();
            return Err(format!("HTTP_{code}:{text}"));
        }
        if !presign_resp.status().is_success() {
            let status = presign_resp.status();
            let text = presign_resp.text().await.unwrap_or_default();
            return Err(format!("{} ({status}): {text}", crate::i18n::pick("申请图片上传失败", "Failed to request image upload")));
        }

        let presign: PresignUploadResponse = presign_resp
            .json()
            .await
            .map_err(|e| format!("{}: {e}", crate::i18n::pick("解析上传响应失败", "Failed to parse upload response")))?;

        if !presign.exists {
            let (Some(upload_id), Some(upload_url)) = (presign.upload_id, presign.upload_url) else {
                return Err(crate::i18n::pick("服务端未返回上传地址", "Server did not return an upload URL").to_string());
            };
            let put_resp = client
                .put(&upload_url)
                .header("Content-Type", mime_type)
                .body(bytes)
                .send()
                .await
                .map_err(|e| format!("{}: {e}", crate::i18n::pick("上传图片到资产网关失败", "Failed to upload image to asset gateway")))?;
            if !put_resp.status().is_success() {
                let status = put_resp.status();
                let text = put_resp.text().await.unwrap_or_default();
                return Err(format!("{} ({status}): {text}", crate::i18n::pick("上传图片失败", "Failed to upload image")));
            }

            let confirm_url = format!(
                "{}/v1/assets/{upload_id}/confirm",
                origin.trim_end_matches('/')
            );
            let confirm_resp = client
                .post(&confirm_url)
                .bearer_auth(access_token)
                .send()
                .await
                .map_err(|e| format!("{}: {e}", crate::i18n::pick("确认图片上传失败", "Failed to confirm image upload")))?;
            if confirm_resp.status().as_u16() == 401 || confirm_resp.status().as_u16() == 403 {
                let code = confirm_resp.status().as_u16();
                let text = confirm_resp.text().await.unwrap_or_default();
                return Err(format!("HTTP_{code}:{text}"));
            }
            if !confirm_resp.status().is_success() {
                let status = confirm_resp.status();
                let text = confirm_resp.text().await.unwrap_or_default();
                return Err(format!("{} ({status}): {text}", crate::i18n::pick("确认图片上传失败", "Failed to confirm image upload")));
            }
        }

        sync_state.assets.insert(
            rel_path.clone(),
            SyncedAssetEntry {
                sha256: digest.clone(),
                remote_ready: true,
            },
        );
        hints.insert(rel_path, digest);
    }

    Ok(hints)
}
