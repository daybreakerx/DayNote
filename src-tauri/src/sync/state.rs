use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub const SYNC_STATE_VERSION: u32 = 1;
pub const SYNC_STATE_FILE_NAME: &str = "sync-state.json";
pub const ACCOUNT_CONFIG_FILE_NAME: &str = "cloud-account.json";

pub const DEFAULT_CN_CLOUD_ORIGIN: &str = "https://note.daybreaker.cn";
pub const DEFAULT_GLOBAL_CLOUD_ORIGIN: &str = "https://note-global.daybreaker.cn";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CloudRegion {
    Cn,
    Global,
}

impl CloudRegion {
    pub fn for_language(lang: crate::i18n::ResolvedLanguage) -> Self {
        match lang {
            crate::i18n::ResolvedLanguage::ZhCn => Self::Cn,
            crate::i18n::ResolvedLanguage::En => Self::Global,
        }
    }

    pub fn default_for_locale() -> Self {
        Self::for_language(crate::i18n::current_language())
    }

    pub fn resolve_origin(self) -> String {
        let allow_override = cfg!(debug_assertions)
            || std::env::var("DAYNOTE_ALLOW_CLOUD_OVERRIDE")
                .ok()
                .is_some_and(|v| v.trim() == "1");
        if allow_override {
            if let Some(url) = read_validated_origin_env("DAYNOTE_CLOUD_URL") {
                return url;
            }
            let region_var = match self {
                Self::Cn => "DAYNOTE_CLOUD_CN_URL",
                Self::Global => "DAYNOTE_CLOUD_GLOBAL_URL",
            };
            if let Some(url) = read_validated_origin_env(region_var) {
                return url;
            }
        }
        match self {
            Self::Cn => DEFAULT_CN_CLOUD_ORIGIN.to_string(),
            Self::Global => DEFAULT_GLOBAL_CLOUD_ORIGIN.to_string(),
        }
    }
}

fn read_validated_origin_env(var_name: &str) -> Option<String> {
    let raw = std::env::var(var_name).ok()?;
    validate_cloud_origin_override(&raw)
}

fn validate_cloud_origin_override(raw: &str) -> Option<String> {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return None;
    }
    let parsed = reqwest::Url::parse(trimmed).ok()?;
    match parsed.scheme() {
        "https" => Some(trimmed.to_string()),
        "http" => {
            let host = parsed.host_str().unwrap_or("");
            if matches!(host, "localhost" | "127.0.0.1" | "::1" | "[::1]") {
                Some(trimmed.to_string())
            } else {
                None
            }
        }
        _ => None,
    }
}

/// Non-sensitive account metadata persisted in app config dir.
/// Sensitive `refresh_token` is NEVER stored here (always stored in OS Keyring).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PersistedAccountConfig {
    pub region: CloudRegion,
    #[serde(default)]
    pub region_manually_selected: bool,
    pub account_id: Option<String>,
    pub email: Option<String>,
    pub display_name: Option<String>,
    pub device_id: Option<String>,
    /// 注销冷静期的计划清除时间（ISO 8601），仅用于界面展示。
    /// 可能为空：云端返回 `ACCOUNT_DELETION_PENDING` 时 `details.deletionScheduledAt` 是可选的。
    /// 因此**是否处于冷静期必须由 `deletion_pending` 单独表达**，不能靠「有没有时间」推断。
    #[serde(default)]
    pub deletion_scheduled_at: Option<String>,
    /// 账号是否处于注销冷静期。
    /// 冷静期内在不发起任何业务请求的情况下就要停止同步循环，
    /// 所以必须独立持久化，重启后无需网络即可生效。
    #[serde(default)]
    pub deletion_pending: bool,
    /// 被动掉登录（刷新令牌失效 / 会话被吊销）的原因文案；主动退出或重新登录时清空。
    #[serde(default)]
    pub auth_expired_reason: Option<String>,
    /// 被动掉登录发生时间（ISO 8601），用于生成稳定的告警静默键。
    #[serde(default)]
    pub auth_expired_at: Option<String>,
    /// 用户点击「不再提示」后的告警静默键。
    #[serde(default)]
    pub dismissed_alert_key: Option<String>,
    #[serde(default = "default_true")]
    pub sync_enabled: bool,
    #[serde(default)]
    pub dismissed_preflight_dir: Option<String>,
}

fn default_true() -> bool {
    true
}

impl Default for PersistedAccountConfig {
    fn default() -> Self {
        Self {
            region: CloudRegion::default_for_locale(),
            region_manually_selected: false,
            account_id: None,
            email: None,
            display_name: None,
            device_id: None,
            deletion_scheduled_at: None,
            deletion_pending: false,
            auth_expired_reason: None,
            auth_expired_at: None,
            dismissed_alert_key: None,
            sync_enabled: true,
            dismissed_preflight_dir: None,
        }
    }
}

impl PersistedAccountConfig {
    pub fn load(config_dir: &Path) -> Self {
        let path = config_dir.join(ACCOUNT_CONFIG_FILE_NAME);
        let Ok(raw) = fs::read_to_string(&path) else {
            return Self::default();
        };
        if raw.trim().is_empty() {
            return Self::default();
        }
        match serde_json::from_str(&raw) {
            Ok(parsed) => parsed,
            Err(_) => {
                backup_corrupt_file(&path);
                Self::default()
            }
        }
    }

    pub fn save(&self, config_dir: &Path) -> Result<(), String> {
        fs::create_dir_all(config_dir).map_err(|e| e.to_string())?;
        let path = config_dir.join(ACCOUNT_CONFIG_FILE_NAME);
        let json = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        atomic_write_file(&path, json.as_bytes())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncedNoteEntry {
    pub remote_id: String,
    #[serde(default)]
    pub last_synced_file_id: Option<String>,
    pub last_synced_title: String,
    pub last_synced_hash: String,
    pub last_synced_color: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_synced_local_color: Option<String>,
    #[serde(default)]
    pub last_synced_starred: bool,
    #[serde(default = "default_true")]
    pub last_synced_mcp_visible: bool,
    pub last_synced_rev: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncedAssetEntry {
    pub sha256: String,
    pub remote_ready: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verified_at: Option<i64>,
}

/// Persisted in `<notes_dir>/.daynote/sync-state.json`.
/// Never deleted on subscription expiry or logout so re-enabling sync resumes cleanly.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncStateFile {
    #[serde(default = "default_version")]
    pub version: u32,
    pub account_id: String,
    pub device_id: String,
    #[serde(default)]
    pub last_cursor: i64,
    #[serde(default)]
    pub notes: HashMap<String, SyncedNoteEntry>,
    #[serde(default)]
    pub assets: HashMap<String, SyncedAssetEntry>,
}

fn default_version() -> u32 {
    SYNC_STATE_VERSION
}

impl SyncStateFile {
    pub fn new(account_id: String, device_id: String) -> Self {
        Self {
            version: SYNC_STATE_VERSION,
            account_id,
            device_id,
            last_cursor: 0,
            notes: HashMap::new(),
            assets: HashMap::new(),
        }
    }

    pub fn path_for(notes_dir: &Path) -> PathBuf {
        notes_dir.join(".daynote").join(SYNC_STATE_FILE_NAME)
    }

    pub fn load(notes_dir: &Path) -> Result<Option<Self>, String> {
        let path = Self::path_for(notes_dir);
        let raw = match fs::read_to_string(&path) {
            Ok(raw) => raw,
            Err(err) if err.kind() == ErrorKind::NotFound => return Ok(None),
            Err(err) => return Err(format!("{}: {err}", crate::i18n::pick("读取 sync-state.json 失败", "Failed to read sync-state.json"))),
        };
        if raw.trim().is_empty() {
            return Ok(None);
        }
        match serde_json::from_str(&raw) {
            Ok(parsed) => Ok(Some(parsed)),
            Err(_) => {
                backup_corrupt_file(&path);
                Ok(None)
            }
        }
    }

    pub fn save(&self, notes_dir: &Path) -> Result<(), String> {
        let path = Self::path_for(notes_dir);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let json = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        atomic_write_file(&path, json.as_bytes())
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncPreflightReport {
    pub has_warnings: bool,
    pub has_obsidian_dir: bool,
    pub has_git_dir: bool,
    pub extra_subdir_count: usize,
    pub top_level_md_count: usize,
    #[serde(default)]
    pub cloud_drive_provider: Option<String>,
    pub warnings: Vec<String>,
}

/// Heuristically detects whether `notes_dir` resides inside a third-party cloud-drive
/// sync folder (OneDrive, Google Drive / My Drive / 我的云端硬盘, Dropbox, iCloud Drive,
/// 坚果云 / Nutstore, 百度网盘 / Baidu Netdisk).
pub fn detect_cloud_drive_provider(path: &Path) -> Option<&'static str> {
    let raw = path.to_string_lossy();
    for segment in raw.split(|c| c == '/' || c == '\\') {
        let trimmed = segment.trim();
        let lower = trimmed.to_ascii_lowercase();
        if lower == "onedrive" || lower.starts_with("onedrive -") || lower.starts_with("onedrive_") {
            return Some("OneDrive");
        }
        if lower == "google drive"
            || lower == "googledrive"
            || lower == "my drive"
            || trimmed == "我的云端硬盘"
            || trimmed.starts_with("我的云端硬盘")
        {
            return Some("Google Drive");
        }
        if lower == "dropbox" || lower.starts_with("dropbox ") {
            return Some("Dropbox");
        }
        if lower == "iclouddrive" || lower == "icloud drive" || lower == "mobile documents" {
            return Some("iCloud Drive");
        }
        if trimmed.contains("坚果云")
            || lower == "nutstore"
            || lower.starts_with("nutstore ")
            || lower.starts_with("nutstore_")
            || lower.starts_with("nutstore-")
        {
            return Some("坚果云");
        }
        if trimmed.contains("百度网盘")
            || trimmed.contains("百度云")
            || lower == "baidunetdisk"
            || lower == "baiduyun"
            || lower == "baidu netdisk"
            || lower.starts_with("baidunetdisk")
        {
            return Some("百度网盘");
        }
    }
    None
}

/// Inspects `notes_dir` before/during sync and returns non-blocking advisory warnings
/// when the directory looks like a large repository or Obsidian vault.
pub fn run_directory_preflight(notes_dir: &Path) -> SyncPreflightReport {
    let mut report = SyncPreflightReport::default();
    let Ok(entries) = fs::read_dir(notes_dir) else {
        return report;
    };

    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if path.is_dir() {
            if name.eq_ignore_ascii_case(".obsidian") {
                report.has_obsidian_dir = true;
            } else if name.eq_ignore_ascii_case(".git") {
                report.has_git_dir = true;
            } else if !name.eq_ignore_ascii_case("assets")
                && !name.eq_ignore_ascii_case(".daynote")
            {
                report.extra_subdir_count += 1;
            }
        } else if path.is_file()
            && !name.starts_with('.')
            && name.to_ascii_lowercase().ends_with(".md")
        {
            report.top_level_md_count += 1;
        }
    }

    if report.has_obsidian_dir || report.has_git_dir {
        let mut names = Vec::new();
        if report.has_obsidian_dir {
            names.push(".obsidian/");
        }
        if report.has_git_dir {
            names.push(".git/");
        }
        let msg = if crate::i18n::is_en() {
            format!(
                "Contains hidden directories ({}) which will not be synced to the cloud",
                names.join(", ")
            )
        } else {
            format!(
                "包含 {} 等隐藏目录，这些目录不会参与云同步",
                names.join("、")
            )
        };
        report.warnings.push(msg);
    }
    if report.extra_subdir_count > 3 {
        let msg = if crate::i18n::is_en() {
            format!(
                "Contains {} subfolders; cloud sync only syncs top-level Markdown files in the root folder",
                report.extra_subdir_count
            )
        } else {
            format!(
                "包含 {} 个子文件夹，云同步仅同步根目录顶层 Markdown 文件",
                report.extra_subdir_count
            )
        };
        report.warnings.push(msg);
    }
    if report.top_level_md_count > 300 {
        let msg = if crate::i18n::is_en() {
            format!(
                "Root folder contains {} Markdown files (above the recommended 300); please verify your account quota",
                report.top_level_md_count
            )
        } else {
            format!(
                "当前根目录有 {} 篇 Markdown（超过 300 篇建议值），请确认未超出账号配额",
                report.top_level_md_count
            )
        };
        report.warnings.push(msg);
    }

    if let Some(provider) = detect_cloud_drive_provider(notes_dir) {
        report.cloud_drive_provider = Some(provider.to_string());
        let msg = if crate::i18n::is_en() {
            format!(
                "Your notes folder is inside a {provider} sync folder. Enabling DayNote Cloud sync at the same time may cause dual-sync conflicts or duplicate copies. Consider moving your notes to a local-only folder."
            )
        } else {
            format!(
                "当前便签目录位于 {provider} 同步文件夹内，同时开启 DayNote Cloud 云同步可能引发双同步冲突或产生冲突副本。建议将便签目录移至纯本地文件夹。"
            )
        };
        report.warnings.push(msg);
    }

    report.has_warnings = !report.warnings.is_empty();
    report
}

pub fn atomic_write_file(target: &Path, bytes: &[u8]) -> Result<(), String> {
    let parent = target
        .parent()
        .ok_or_else(|| "target path has no parent".to_string())?;
    fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    let name = target
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("file");
    let tmp = parent.join(format!(
        ".{name}.{}.tmp",
        &Uuid::new_v4().simple().to_string()[..8]
    ));
    let write_result = (|| -> std::io::Result<()> {
        let mut file = File::create(&tmp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        Ok(())
    })();
    if let Err(err) = write_result {
        let _ = fs::remove_file(&tmp);
        return Err(err.to_string());
    }

    let mut last_err = None;
    for attempt in 0..3 {
        match fs::rename(&tmp, target) {
            Ok(()) => return Ok(()),
            Err(err) if err.kind() == ErrorKind::PermissionDenied && attempt < 2 => {
                last_err = Some(err);
                thread::sleep(Duration::from_millis(20));
            }
            Err(err) => {
                last_err = Some(err);
                break;
            }
        }
    }

    let _ = fs::remove_file(&tmp);
    Err(last_err
        .map(|e| e.to_string())
        .unwrap_or_else(|| "failed to rename temporary file".to_string()))
}

fn backup_corrupt_file(path: &Path) {
    let Some(file_name) = path.file_name().and_then(|n| n.to_str()) else {
        return;
    };
    let backup_path = path.with_file_name(format!("{file_name}.corrupt"));
    if fs::rename(path, &backup_path).is_err() {
        let _ = fs::copy(path, &backup_path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_supported_cloud_drive_providers_case_insensitively() {
        assert_eq!(
            detect_cloud_drive_provider(Path::new(r"C:\Users\alice\OneDrive\Notes")),
            Some("OneDrive")
        );
        assert_eq!(
            detect_cloud_drive_provider(Path::new("/home/alice/onedrive - contoso/notes")),
            Some("OneDrive")
        );
        assert_eq!(
            detect_cloud_drive_provider(Path::new("/Users/alice/Google Drive/My Drive/DayNote")),
            Some("Google Drive")
        );
        assert_eq!(
            detect_cloud_drive_provider(Path::new("G:/My Drive/便签")),
            Some("Google Drive")
        );
        assert_eq!(
            detect_cloud_drive_provider(Path::new(r"G:\我的云端硬盘\DayNote")),
            Some("Google Drive")
        );
        assert_eq!(
            detect_cloud_drive_provider(Path::new(r"D:\我的坚果云\DayNote")),
            Some("坚果云")
        );
        assert_eq!(
            detect_cloud_drive_provider(Path::new("/Users/alice/Nutstore Files/notes")),
            Some("坚果云")
        );
        assert_eq!(
            detect_cloud_drive_provider(Path::new(r"D:\百度网盘\DayNote")),
            Some("百度网盘")
        );
        assert_eq!(
            detect_cloud_drive_provider(Path::new(r"D:\BaiduNetdisk\DayNote")),
            Some("百度网盘")
        );
        assert_eq!(
            detect_cloud_drive_provider(Path::new("/Users/alice/Dropbox/notes")),
            Some("Dropbox")
        );
        assert_eq!(
            detect_cloud_drive_provider(Path::new("/Users/alice/Library/Mobile Documents/iCloudDrive/DayNote")),
            Some("iCloud Drive")
        );
        assert_eq!(
            detect_cloud_drive_provider(Path::new("/home/alice/Documents/DayNote")),
            None
        );
    }

    #[test]
    fn corrupt_sync_state_and_account_config_create_corrupt_backups() {
        let dir = std::env::temp_dir().join(format!(
            "daynote-corrupt-state-test-{}",
            Uuid::new_v4().simple()
        ));
        let meta_dir = dir.join(".daynote");
        fs::create_dir_all(&meta_dir).unwrap();

        let sync_path = SyncStateFile::path_for(&dir);
        fs::write(&sync_path, "{ broken sync state").unwrap();
        let loaded_sync = SyncStateFile::load(&dir).unwrap();
        assert!(loaded_sync.is_none());
        let sync_backup = meta_dir.join("sync-state.json.corrupt");
        assert!(sync_backup.is_file());
        assert_eq!(
            fs::read_to_string(&sync_backup).unwrap(),
            "{ broken sync state"
        );

        let account_path = dir.join(ACCOUNT_CONFIG_FILE_NAME);
        fs::write(&account_path, "{ broken account config").unwrap();
        let loaded_account = PersistedAccountConfig::load(&dir);
        assert!(loaded_account.account_id.is_none());
        let account_backup = dir.join("cloud-account.json.corrupt");
        assert!(account_backup.is_file());
        assert_eq!(
            fs::read_to_string(&account_backup).unwrap(),
            "{ broken account config"
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn preflight_flags_cloud_drive_warning_for_missing_or_empty_dir() {
        let report = run_directory_preflight(Path::new("/tmp/nonexistent/Dropbox/DayNote"));
        // Missing directory returns early without warning, matching existing behavior.
        assert!(!report.has_warnings);

        let dir = std::env::temp_dir().join(format!(
            "daynote-preflight-test-{}",
            Uuid::new_v4().simple()
        ));
        let nested = dir.join("OneDrive").join("Notes");
        fs::create_dir_all(&nested).unwrap();
        let report = run_directory_preflight(&nested);
        assert!(report.has_warnings);
        assert_eq!(report.cloud_drive_provider.as_deref(), Some("OneDrive"));
        assert!(report.warnings.iter().any(|w| w.contains("OneDrive")));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn cloud_region_maps_from_resolved_language_and_defaults_manual_flag_false() {
        assert_eq!(
            CloudRegion::for_language(crate::i18n::ResolvedLanguage::ZhCn),
            CloudRegion::Cn
        );
        assert_eq!(
            CloudRegion::for_language(crate::i18n::ResolvedLanguage::En),
            CloudRegion::Global
        );

        let legacy_json = r#"{"region":"cn","accountId":null,"email":null,"displayName":null,"deviceId":null}"#;
        let parsed: PersistedAccountConfig = serde_json::from_str(legacy_json).unwrap();
        assert_eq!(parsed.region, CloudRegion::Cn);
        assert!(!parsed.region_manually_selected);
    }

    #[test]
    fn cloud_origin_override_enforces_https_except_loopback() {
        assert_eq!(
            validate_cloud_origin_override("https://staging.daynote.app/"),
            Some("https://staging.daynote.app".to_string())
        );
        assert_eq!(
            validate_cloud_origin_override("http://localhost:3000/"),
            Some("http://localhost:3000".to_string())
        );
        assert_eq!(
            validate_cloud_origin_override("http://127.0.0.1:8787"),
            Some("http://127.0.0.1:8787".to_string())
        );
        assert_eq!(validate_cloud_origin_override("http://evil.example.com"), None);
        assert_eq!(validate_cloud_origin_override("javascript:alert(1)"), None);
        assert_eq!(validate_cloud_origin_override("   "), None);
    }
}
