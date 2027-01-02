use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use base64::Engine;
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use url::Url;

use crate::runtime_env::{atomic_write_bytes, atomic_write_text};

pub const AVATAR_CACHE_DIR_NAME: &str = "avatar-cache";
pub const MAX_AVATAR_BYTES: usize = 512 * 1024;
const AVATAR_FETCH_TIMEOUT_SECS: u64 = 10;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AvatarCacheMeta {
    pub mime: String,
    pub source_key: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CachedAvatar {
    pub data_url: String,
    pub source_key: String,
    pub mime: String,
}

/// Strips signed query parameters and fragments from an avatar URL so rotating
/// HMAC signatures for the same underlying avatar object normalize to the same key.
pub fn normalize_avatar_source_key(raw_url: &str) -> String {
    let trimmed = raw_url.trim();
    if let Ok(mut parsed) = Url::parse(trimmed) {
        parsed.set_query(None);
        parsed.set_fragment(None);
        return parsed.to_string();
    }
    trimmed
        .split(['?', '#'])
        .next()
        .unwrap_or(trimmed)
        .to_string()
}

/// Validates common raster image magic numbers (PNG, JPEG, GIF, WebP).
/// Rejects HTML error pages, JSON payloads, SVGs, or truncated/empty files.
pub fn detect_image_mime(bytes: &[u8]) -> Option<&'static str> {
    if bytes.len() < 12 {
        return None;
    }
    if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        return Some("image/png");
    }
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return Some("image/jpeg");
    }
    if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        return Some("image/gif");
    }
    if bytes.starts_with(b"RIFF") && &bytes[8..12] == b"WEBP" {
        return Some("image/webp");
    }
    None
}

pub fn encode_avatar_data_url(mime: &str, bytes: &[u8]) -> String {
    format!("data:{mime};base64,{}", BASE64_STANDARD.encode(bytes))
}

fn sanitize_account_id(account_id: &str) -> String {
    let clean: String = account_id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if clean.is_empty() {
        "default".to_string()
    } else {
        clean
    }
}

fn cache_paths(config_dir: &Path, account_id: &str) -> (PathBuf, PathBuf) {
    let dir = config_dir.join(AVATAR_CACHE_DIR_NAME);
    let safe = sanitize_account_id(account_id);
    (dir.join(format!("{safe}.bin")), dir.join(format!("{safe}.meta.json")))
}

pub fn load_cached_avatar(config_dir: &Path, account_id: &str) -> Option<CachedAvatar> {
    let (bin_path, meta_path) = cache_paths(config_dir, account_id);
    let bytes = fs::read(&bin_path).ok()?;
    if bytes.is_empty() || bytes.len() > MAX_AVATAR_BYTES {
        return None;
    }
    let detected_mime = detect_image_mime(&bytes)?;
    let meta = fs::read_to_string(&meta_path)
        .ok()
        .and_then(|raw| serde_json::from_str::<AvatarCacheMeta>(&raw).ok());
    let mime = meta
        .as_ref()
        .map(|m| m.mime.as_str())
        .filter(|m| *m == detected_mime)
        .unwrap_or(detected_mime)
        .to_string();
    let source_key = meta.map(|m| m.source_key).unwrap_or_default();
    let data_url = encode_avatar_data_url(&mime, &bytes);
    Some(CachedAvatar {
        data_url,
        source_key,
        mime,
    })
}

pub fn save_cached_avatar(
    config_dir: &Path,
    account_id: &str,
    source_key: &str,
    bytes: &[u8],
) -> Result<CachedAvatar, String> {
    if bytes.is_empty() {
        return Err("Avatar payload is empty".to_string());
    }
    if bytes.len() > MAX_AVATAR_BYTES {
        return Err(format!(
            "Avatar exceeds max size ({} > {} bytes)",
            bytes.len(),
            MAX_AVATAR_BYTES
        ));
    }
    let Some(mime) = detect_image_mime(bytes) else {
        return Err("Avatar payload is not a supported image format".to_string());
    };
    let (bin_path, meta_path) = cache_paths(config_dir, account_id);
    atomic_write_bytes(&bin_path, bytes)?;
    let meta = AvatarCacheMeta {
        mime: mime.to_string(),
        source_key: source_key.to_string(),
    };
    let meta_json = serde_json::to_string(&meta).map_err(|e| e.to_string())?;
    atomic_write_text(&meta_path, &meta_json)?;
    Ok(CachedAvatar {
        data_url: encode_avatar_data_url(mime, bytes),
        source_key: meta.source_key,
        mime: meta.mime,
    })
}

pub fn clear_cached_avatar(config_dir: &Path, account_id: &str) {
    let (bin_path, meta_path) = cache_paths(config_dir, account_id);
    let _ = fs::remove_file(&bin_path);
    let _ = fs::remove_file(&meta_path);
}

/// Downloads avatar image bytes with bounded timeout and byte limit, validates the magic header,
/// and atomically writes the result into `<config_dir>/avatar-cache/`.
pub async fn fetch_and_cache_avatar(
    client: &reqwest::Client,
    config_dir: &Path,
    account_id: &str,
    avatar_url: &str,
) -> Result<CachedAvatar, String> {
    let trimmed = avatar_url.trim();
    if trimmed.is_empty() {
        return Err("Avatar URL is empty".to_string());
    }
    let parsed = Url::parse(trimmed).map_err(|e| format!("Invalid avatar URL: {e}"))?;
    if !matches!(parsed.scheme(), "https" | "http") {
        return Err("Unsupported avatar URL scheme".to_string());
    }

    let resp = client
        .get(trimmed)
        .timeout(Duration::from_secs(AVATAR_FETCH_TIMEOUT_SECS))
        .send()
        .await
        .map_err(|e| format!("Avatar download failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Avatar download returned HTTP {}", resp.status().as_u16()));
    }
    if let Some(len) = resp.content_length() {
        if len as usize > MAX_AVATAR_BYTES {
            return Err(format!("Avatar content-length exceeds {MAX_AVATAR_BYTES} bytes"));
        }
    }

    let mut bytes = Vec::with_capacity(
        resp.content_length()
            .map(|n| (n as usize).min(MAX_AVATAR_BYTES))
            .unwrap_or(16 * 1024),
    );
    let mut stream = resp.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| format!("Avatar stream error: {e}"))?;
        if bytes.len().saturating_add(chunk.len()) > MAX_AVATAR_BYTES {
            return Err(format!("Avatar exceeds max size of {MAX_AVATAR_BYTES} bytes"));
        }
        bytes.extend_from_slice(&chunk);
    }

    let source_key = normalize_avatar_source_key(trimmed);
    save_cached_avatar(config_dir, account_id, &source_key, &bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    fn sample_png() -> Vec<u8> {
        // Minimal PNG header + padding >= 12 bytes
        vec![
            0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48,
            0x44, 0x52,
        ]
    }

    fn sample_webp() -> Vec<u8> {
        b"RIFF\x24\x00\x00\x00WEBPVP8 ".to_vec()
    }

    #[test]
    fn normalizes_avatar_urls_by_stripping_signed_query_params() {
        let a = normalize_avatar_source_key(
            "https://note.daybreaker.cn/v1/avatars/u1?exp=1700000000&sig=abc123#frag",
        );
        let b = normalize_avatar_source_key(
            "https://note.daybreaker.cn/v1/avatars/u1?exp=1800000000&sig=def456",
        );
        assert_eq!(a, "https://note.daybreaker.cn/v1/avatars/u1");
        assert_eq!(a, b);
    }

    #[test]
    fn validates_image_magic_numbers_and_rejects_non_images() {
        assert_eq!(detect_image_mime(&sample_png()), Some("image/png"));
        assert_eq!(
            detect_image_mime(&[0xFF, 0xD8, 0xFF, 0xE0, 0, 0, 0, 0, 0, 0, 0, 0]),
            Some("image/jpeg")
        );
        assert_eq!(detect_image_mime(b"GIF89a12345678"), Some("image/gif"));
        assert_eq!(detect_image_mime(&sample_webp()), Some("image/webp"));
        assert_eq!(detect_image_mime(b"<html><body>404</body></html>"), None);
        assert_eq!(detect_image_mime(b"<svg xmlns='http://www.w3.org/2000/svg'/>"), None);
        assert_eq!(detect_image_mime(b"short"), None);
    }

    #[test]
    fn saves_loads_and_clears_avatar_cache_and_enforces_size_limit() {
        let dir = std::env::temp_dir().join(format!(
            "daynote-avatar-cache-test-{}",
            Uuid::new_v4().simple()
        ));
        fs::create_dir_all(&dir).unwrap();

        let png = sample_png();
        let saved = save_cached_avatar(
            &dir,
            "acct-42",
            "https://note.daybreaker.cn/v1/avatars/acct-42",
            &png,
        )
        .expect("save png avatar");
        assert!(saved.data_url.starts_with("data:image/png;base64,"));
        assert_eq!(saved.mime, "image/png");

        let loaded = load_cached_avatar(&dir, "acct-42").expect("load cached avatar");
        assert_eq!(loaded, saved);

        // Reject oversized payloads
        let mut huge = sample_png();
        huge.resize(MAX_AVATAR_BYTES + 1, 0);
        assert!(save_cached_avatar(&dir, "acct-42", "k", &huge).is_err());

        // Reject invalid magic
        assert!(save_cached_avatar(&dir, "acct-42", "k", b"<html>not an image</html>").is_err());

        clear_cached_avatar(&dir, "acct-42");
        assert!(load_cached_avatar(&dir, "acct-42").is_none());

        let _ = fs::remove_dir_all(&dir);
    }
}
