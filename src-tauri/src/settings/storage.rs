use std::fs;
use std::path::{Path, PathBuf};

use tauri::{AppHandle, Manager};
use tauri_plugin_global_shortcut::Shortcut;

use super::types::{PersistedSettings, ShortcutAction, ShortcutConfig};

/// Resolves initial onboarding & welcome-cloud-guide flags cleanly without disturbing
/// existing users upgrading from prior versions or users who have signed in before.
/// Returns `(onboarding_account_shown, welcome_cloud_guide_dismissed)`.
pub(crate) fn resolve_onboarding_flags(
    settings_file_existed: bool,
    account_ever_logged_in: bool,
    persisted_onboarding_shown: Option<bool>,
    persisted_guide_dismissed: Option<bool>,
) -> (bool, bool) {
    let default_dismissed = settings_file_existed || account_ever_logged_in;
    let onboarding_shown =
        persisted_onboarding_shown.unwrap_or(default_dismissed) || account_ever_logged_in;
    let guide_dismissed =
        persisted_guide_dismissed.unwrap_or(default_dismissed) || account_ever_logged_in;
    (onboarding_shown, guide_dismissed)
}

pub(super) fn has_existing_cloud_account_history(config_dir: &Path) -> bool {
    let account = crate::sync::state::PersistedAccountConfig::load(config_dir);
    account.account_id.is_some()
        || account.auth_expired_at.is_some()
        || account.auth_expired_reason.is_some()
}

pub fn resolve_notes_dir(
    env_override_dir: Option<&Path>,
    configured_notes_dir: Option<&Path>,
    default_notes_dir: &Path,
) -> PathBuf {
    if let Some(env_dir) = env_override_dir {
        return env_dir.to_path_buf();
    }
    if let Some(custom) = configured_notes_dir {
        if !custom.as_os_str().is_empty() {
            return custom.to_path_buf();
        }
    }
    default_notes_dir.to_path_buf()
}

pub fn normalize_shortcut_config(config: ShortcutConfig) -> ShortcutConfig {
    let clean = |value: Option<String>| -> Option<String> {
        value.and_then(|raw| {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_string())
            }
        })
    };
    ShortcutConfig {
        new_note: clean(config.new_note),
        show_all: clean(config.show_all),
        hide_all: clean(config.hide_all),
        cheat_sheet: clean(config.cheat_sheet),
    }
}

/// Detects duplicate shortcuts within a config by both raw text (case-insensitive) and
/// parsed `Shortcut` equality (so aliases like `Ctrl+Alt+N` and `Alt+Ctrl+N` collide).
pub fn has_duplicate_shortcuts(config: &ShortcutConfig) -> bool {
    let mut raw_seen: Vec<String> = Vec::new();
    let mut parsed_seen: Vec<Shortcut> = Vec::new();
    for action in ShortcutAction::ALL {
        let Some(raw) = config.get(action) else {
            continue;
        };
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        let lower = trimmed.to_ascii_lowercase();
        if raw_seen.iter().any(|seen| seen == &lower) {
            return true;
        }
        raw_seen.push(lower);
        if let Ok(parsed) = trimmed.parse::<Shortcut>() {
            if parsed_seen.iter().any(|seen| *seen == parsed) {
                return true;
            }
            parsed_seen.push(parsed);
        }
    }
    false
}

fn backup_corrupt_settings(path: &Path, reason: &str) -> String {
    let ts = chrono::Utc::now().timestamp();
    let backup_name = format!("settings.json.corrupt-{ts}");
    let backup_path = path
        .parent()
        .map(|p| p.join(&backup_name))
        .unwrap_or_else(|| PathBuf::from(&backup_name));
    let backed_up =
        fs::rename(path, &backup_path).is_ok() || fs::copy(path, &backup_path).is_ok();
    eprintln!(
        "[DayNote] warn: settings.json is corrupt ({reason}); backed_up={backed_up}, backup={}",
        backup_path.display()
    );
    if backed_up {
        backup_name
    } else {
        "settings.json".to_string()
    }
}

pub(super) fn load_persisted_settings(path: &Path) -> (PersistedSettings, Option<String>) {
    let raw = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return (PersistedSettings::default(), None);
        }
        Err(err) if err.kind() == std::io::ErrorKind::InvalidData => {
            let notice = backup_corrupt_settings(path, &err.to_string());
            return (PersistedSettings::default(), Some(notice));
        }
        Err(_) => return (PersistedSettings::default(), None),
    };
    match serde_json::from_str::<PersistedSettings>(&raw) {
        Ok(parsed) => (parsed, None),
        Err(err) => {
            let notice = backup_corrupt_settings(path, &err.to_string());
            (PersistedSettings::default(), Some(notice))
        }
    }
}

pub(super) fn atomic_write_text(path: &Path, contents: &str) -> Result<(), String> {
    use std::io::Write;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let tmp_path = path.with_extension("json.tmp");
    {
        let mut file = fs::File::create(&tmp_path).map_err(|e| e.to_string())?;
        file.write_all(contents.as_bytes())
            .map_err(|e| e.to_string())?;
        file.sync_all().map_err(|e| e.to_string())?;
    }
    let mut last_error = None;
    for attempt in 0..3 {
        match fs::rename(&tmp_path, path) {
            Ok(()) => return Ok(()),
            Err(err)
                if err.kind() == std::io::ErrorKind::PermissionDenied && attempt < 2 =>
            {
                last_error = Some(err);
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            Err(err) => {
                last_error = Some(err);
                break;
            }
        }
    }
    let _ = fs::remove_file(&tmp_path);
    Err(last_error
        .map(|err| err.to_string())
        .unwrap_or_else(|| {
            crate::i18n::pick("替换 settings.json 失败", "Failed to replace settings.json")
                .to_string()
        }))
}

fn is_dev_isolated_mode() -> bool {
    if !cfg!(debug_assertions) {
        return false;
    }
    !matches!(
        std::env::var("DAYNOTE_USE_PROD_DATA").ok().as_deref(),
        Some("1" | "true" | "TRUE")
    )
}

fn env_profile_dir() -> Option<PathBuf> {
    std::env::var("DAYNOTE_PROFILE_DIR")
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

fn dev_profile_root(app: &AppHandle) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .filter(|dir| dir.is_dir())
        .map(|dir| dir.join(".daynote-dev"))
        .unwrap_or_else(|| {
            app.path()
                .app_data_dir()
                .unwrap_or_else(|_| PathBuf::from("."))
                .join("dev")
        })
}

pub(super) fn resolve_profile_paths(app: &AppHandle) -> (PathBuf, PathBuf, bool) {
    if let Some(profile_dir) = env_profile_dir() {
        return (
            profile_dir.join("notes"),
            profile_dir.join("settings.json"),
            true,
        );
    }

    if is_dev_isolated_mode() {
        let dev_root = dev_profile_root(app);
        return (
            dev_root.join("notes"),
            dev_root.join("settings.json"),
            true,
        );
    }

    let default_notes_dir = app
        .path()
        .app_data_dir()
        .unwrap_or_else(|_| PathBuf::from("."))
        .join("notes");
    let settings_path = app
        .path()
        .app_config_dir()
        .unwrap_or_else(|_| PathBuf::from("."))
        .join("settings.json");
    (default_notes_dir, settings_path, false)
}

/// Returns the isolated WebView data directory for non-production profiles.
///
/// Production builds return `None` so Tauri/Wry keep their default per-identifier
/// `EBWebView` directory. Dev-isolated builds and `DAYNOTE_PROFILE_DIR` profiles must
/// never share that directory with an installed app instance: WebView2 apps pointing at
/// the same user data directory attach to the same browser/GPU process, which breaks
/// account-switch recovery and cross-version testing.
pub fn resolve_webview_data_dir(app: &AppHandle) -> Option<PathBuf> {
    if let Some(profile_dir) = env_profile_dir() {
        return Some(profile_dir.join("webview"));
    }
    if is_dev_isolated_mode() {
        return Some(dev_profile_root(app).join("webview"));
    }
    None
}
