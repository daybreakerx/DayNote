use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use daynote_core::NoteColor;
use crate::i18n::{AppLanguage, ResolvedLanguage};
use serde::{Deserialize, Serialize};
use tauri::window::Color;
use tauri::{AppHandle, Emitter, Manager, WebviewUrl};
#[cfg(not(any(target_os = "android", target_os = "ios")))]
use tauri_plugin_autostart::ManagerExt;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut};

pub const SETTINGS_CHANGED_EVENT: &str = "daynote://settings-changed";
pub const SETTINGS_WINDOW_LABEL: &str = "settings";

pub const DEFAULT_DOCK_STRIP_WIDTH: u32 = 10;
pub const MIN_DOCK_STRIP_WIDTH: u32 = 2;
pub const MAX_DOCK_STRIP_WIDTH: u32 = 20;

pub const DEFAULT_DOCK_PEEK_WIDTH: u32 = 4;
pub const MIN_DOCK_PEEK_WIDTH: u32 = 2;
pub const MAX_DOCK_PEEK_WIDTH: u32 = 14;

pub const DEFAULT_DOCK_HANDLE_LENGTH: u32 = 52;
pub const MIN_DOCK_HANDLE_LENGTH: u32 = 24;
pub const MAX_DOCK_HANDLE_LENGTH: u32 = 160;

pub const DEFAULT_DOCUMENT_CONTENT_WIDTH: u32 = 768;
pub const MIN_DOCUMENT_CONTENT_WIDTH: u32 = 480;
pub const MAX_DOCUMENT_CONTENT_WIDTH: u32 = 1400;

pub const DEFAULT_NOTE_FONT_SIZE: u32 = 14;
pub const MIN_NOTE_FONT_SIZE: u32 = 11;
pub const MAX_NOTE_FONT_SIZE: u32 = 24;

pub const DEFAULT_DOCUMENT_FONT_SIZE: u32 = 14;
pub const MIN_DOCUMENT_FONT_SIZE: u32 = 11;
pub const MAX_DOCUMENT_FONT_SIZE: u32 = 28;

pub fn clamp_dock_strip_width(width: u32) -> u32 {
    width.clamp(MIN_DOCK_STRIP_WIDTH, MAX_DOCK_STRIP_WIDTH)
}

pub fn clamp_dock_peek_width(width: u32) -> u32 {
    width.clamp(MIN_DOCK_PEEK_WIDTH, MAX_DOCK_PEEK_WIDTH)
}

pub fn clamp_dock_handle_length(length: u32) -> u32 {
    length.clamp(MIN_DOCK_HANDLE_LENGTH, MAX_DOCK_HANDLE_LENGTH)
}

pub fn clamp_document_content_width(width: u32) -> u32 {
    width.clamp(MIN_DOCUMENT_CONTENT_WIDTH, MAX_DOCUMENT_CONTENT_WIDTH)
}

pub fn clamp_note_font_size(size: u32) -> u32 {
    size.clamp(MIN_NOTE_FONT_SIZE, MAX_NOTE_FONT_SIZE)
}

pub fn clamp_document_font_size(size: u32) -> u32 {
    size.clamp(MIN_DOCUMENT_FONT_SIZE, MAX_DOCUMENT_FONT_SIZE)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ShortcutAction {
    NewNote,
    ShowAll,
    HideAll,
    CheatSheet,
}

impl ShortcutAction {
    pub const ALL: [ShortcutAction; 4] = [
        ShortcutAction::NewNote,
        ShortcutAction::ShowAll,
        ShortcutAction::HideAll,
        ShortcutAction::CheatSheet,
    ];
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ShortcutConfig {
    pub new_note: Option<String>,
    pub show_all: Option<String>,
    pub hide_all: Option<String>,
    pub cheat_sheet: Option<String>,
}

impl Default for ShortcutConfig {
    fn default() -> Self {
        Self {
            new_note: Some("CommandOrControl+Alt+N".to_string()),
            show_all: Some("CommandOrControl+Alt+S".to_string()),
            hide_all: None,
            cheat_sheet: Some("CommandOrControl+Alt+Slash".to_string()),
        }
    }
}

impl ShortcutConfig {
    pub fn get(&self, action: ShortcutAction) -> Option<&str> {
        match action {
            ShortcutAction::NewNote => self.new_note.as_deref(),
            ShortcutAction::ShowAll => self.show_all.as_deref(),
            ShortcutAction::HideAll => self.hide_all.as_deref(),
            ShortcutAction::CheatSheet => self.cheat_sheet.as_deref(),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ShortcutRegistrationStatus {
    pub new_note_conflict: Option<String>,
    pub show_all_conflict: Option<String>,
    pub hide_all_conflict: Option<String>,
    pub cheat_sheet_conflict: Option<String>,
}

impl ShortcutRegistrationStatus {
    pub fn get(&self, action: ShortcutAction) -> Option<&str> {
        match action {
            ShortcutAction::NewNote => self.new_note_conflict.as_deref(),
            ShortcutAction::ShowAll => self.show_all_conflict.as_deref(),
            ShortcutAction::HideAll => self.hide_all_conflict.as_deref(),
            ShortcutAction::CheatSheet => self.cheat_sheet_conflict.as_deref(),
        }
    }

    pub fn set(&mut self, action: ShortcutAction, value: Option<String>) {
        match action {
            ShortcutAction::NewNote => self.new_note_conflict = value,
            ShortcutAction::ShowAll => self.show_all_conflict = value,
            ShortcutAction::HideAll => self.hide_all_conflict = value,
            ShortcutAction::CheatSheet => self.cheat_sheet_conflict = value,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ShortcutConflictKind {
    Invalid,
    Duplicate,
    Occupied,
}

impl ShortcutConflictKind {
    fn localized_message(self, lang: ResolvedLanguage) -> String {
        match (self, lang) {
            (Self::Invalid, ResolvedLanguage::ZhCn) => "快捷键格式无效".to_string(),
            (Self::Invalid, ResolvedLanguage::En) => "Invalid shortcut format".to_string(),
            (Self::Duplicate, ResolvedLanguage::ZhCn) => "与另一个 DayNote 快捷键重复".to_string(),
            (Self::Duplicate, ResolvedLanguage::En) => {
                "Conflicts with another DayNote shortcut".to_string()
            }
            (Self::Occupied, ResolvedLanguage::ZhCn) => {
                "该快捷键已被系统或其他程序占用，请更换".to_string()
            }
            (Self::Occupied, ResolvedLanguage::En) => {
                "This shortcut is already in use by the system or another app".to_string()
            }
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct ShortcutConflictState {
    new_note: Option<ShortcutConflictKind>,
    show_all: Option<ShortcutConflictKind>,
    hide_all: Option<ShortcutConflictKind>,
    cheat_sheet: Option<ShortcutConflictKind>,
}

impl ShortcutConflictState {
    fn get(&self, action: ShortcutAction) -> Option<ShortcutConflictKind> {
        match action {
            ShortcutAction::NewNote => self.new_note,
            ShortcutAction::ShowAll => self.show_all,
            ShortcutAction::HideAll => self.hide_all,
            ShortcutAction::CheatSheet => self.cheat_sheet,
        }
    }

    fn set(&mut self, action: ShortcutAction, value: Option<ShortcutConflictKind>) {
        match action {
            ShortcutAction::NewNote => self.new_note = value,
            ShortcutAction::ShowAll => self.show_all = value,
            ShortcutAction::HideAll => self.hide_all = value,
            ShortcutAction::CheatSheet => self.cheat_sheet = value,
        }
    }

    fn to_registration_status(&self) -> ShortcutRegistrationStatus {
        self.to_registration_status_for(crate::i18n::current_language())
    }

    fn to_registration_status_for(&self, lang: ResolvedLanguage) -> ShortcutRegistrationStatus {
        ShortcutRegistrationStatus {
            new_note_conflict: self.new_note.map(|k| k.localized_message(lang)),
            show_all_conflict: self.show_all.map(|k| k.localized_message(lang)),
            hide_all_conflict: self.hide_all.map(|k| k.localized_message(lang)),
            cheat_sheet_conflict: self.cheat_sheet.map(|k| k.localized_message(lang)),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AutostartMode {
    Registry,
    Msix,
    Unsupported,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DockHideMode {
    #[default]
    Strip,
    Tag,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum NewNoteMode {
    #[default]
    Window,
    Tab,
}

fn default_auto_check_updates() -> bool {
    true
}

fn default_telemetry_enabled() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsSnapshot {
    pub notes_dir: String,
    pub default_notes_dir: String,
    pub is_custom_notes_dir: bool,
    pub env_override_dir: Option<String>,
    pub autostart_enabled: bool,
    pub autostart_supported: bool,
    pub autostart_mode: AutostartMode,
    pub autostart_note: Option<String>,
    pub shortcuts: ShortcutConfig,
    pub shortcut_status: ShortcutRegistrationStatus,
    pub dock_hide_mode: DockHideMode,
    pub dock_strip_width: u32,
    pub dock_peek_width: u32,
    pub dock_handle_length: u32,
    pub default_note_color: NoteColor,
    pub new_note_mode: NewNoteMode,
    pub document_content_width: u32,
    pub note_font_size: u32,
    pub document_font_size: u32,
    pub language: AppLanguage,
    pub resolved_language: ResolvedLanguage,
    #[serde(default = "default_auto_check_updates")]
    pub auto_check_updates: bool,
    #[serde(default)]
    pub auto_download_updates: bool,
    #[serde(default)]
    pub notified_update_version: Option<String>,
    #[serde(default)]
    pub skipped_update_version: Option<String>,
    #[serde(default)]
    pub welcome_cloud_guide_dismissed: bool,
    #[serde(default = "default_telemetry_enabled")]
    pub telemetry_enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub corrupt_settings_notice: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShortcutCheckResult {
    pub available: bool,
    pub conflict_reason: Option<String>,
}

impl ShortcutCheckResult {
    fn unavailable(reason: &str) -> Self {
        Self {
            available: false,
            conflict_reason: Some(reason.to_string()),
        }
    }

    fn available() -> Self {
        Self {
            available: true,
            conflict_reason: None,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct PersistedSettings {
    notes_dir: Option<String>,
    shortcuts: ShortcutConfig,
    #[serde(skip_serializing_if = "Option::is_none")]
    dev_autostart_enabled: Option<bool>,
    #[serde(default)]
    autostart_initialized: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    dock_hide_mode: Option<DockHideMode>,
    #[serde(skip_serializing_if = "Option::is_none")]
    dock_strip_width: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    dock_peek_width: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    dock_handle_length: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    default_note_color: Option<NoteColor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    new_note_mode: Option<NewNoteMode>,
    #[serde(skip_serializing_if = "Option::is_none")]
    document_content_width: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    note_font_size: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    document_font_size: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    language: Option<AppLanguage>,
    #[serde(skip_serializing_if = "Option::is_none")]
    auto_check_updates: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    auto_download_updates: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    notified_update_version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    skipped_update_version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    onboarding_account_shown: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    welcome_cloud_guide_dismissed: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    telemetry_enabled: Option<bool>,
}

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

fn has_existing_cloud_account_history(config_dir: &Path) -> bool {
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

fn load_persisted_settings(path: &Path) -> (PersistedSettings, Option<String>) {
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

fn atomic_write_text(path: &Path, contents: &str) -> Result<(), String> {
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

fn resolve_profile_paths(app: &AppHandle) -> (PathBuf, PathBuf, bool) {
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

pub struct SettingsManager {
    settings_path: PathBuf,
    default_notes_dir: PathBuf,
    env_override_dir: Option<PathBuf>,
    dev_isolated: bool,
    corrupt_backup_file: Option<String>,
    config: Mutex<PersistedSettings>,
    registered: Mutex<HashMap<Shortcut, ShortcutAction>>,
    status: Mutex<ShortcutConflictState>,
}

impl SettingsManager {
    pub fn new(app: &AppHandle) -> Self {
        let (default_notes_dir, settings_path, dev_isolated) = resolve_profile_paths(app);
        let env_override_dir = std::env::var("DAYNOTE_DIR")
            .ok()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
            .map(PathBuf::from);
        let settings_file_existed = settings_path.exists();
        let config_dir = settings_path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));
        let account_ever_logged_in = has_existing_cloud_account_history(&config_dir);
        let (mut config, corrupt_backup_file) = load_persisted_settings(&settings_path);
        let (onboarding_shown, guide_dismissed) = resolve_onboarding_flags(
            settings_file_existed,
            account_ever_logged_in,
            config.onboarding_account_shown,
            config.welcome_cloud_guide_dismissed,
        );
        config.onboarding_account_shown = Some(onboarding_shown);
        config.welcome_cloud_guide_dismissed = Some(guide_dismissed);
        let resolved_lang = crate::i18n::resolve_language(config.language.unwrap_or_default());
        crate::i18n::set_current_language(resolved_lang);
        Self {
            settings_path,
            default_notes_dir,
            env_override_dir,
            dev_isolated,
            corrupt_backup_file,
            config: Mutex::new(config),
            registered: Mutex::new(HashMap::new()),
            status: Mutex::new(ShortcutConflictState::default()),
        }
    }

    /// Atomically claims the one-time first-install account onboarding launch.
    /// Returns `true` only once on a fresh install where no prior `settings.json` or account existed,
    /// immediately persisting `onboarding_account_shown = true`.
    pub fn claim_onboarding_account_launch(&self) -> bool {
        let should_show = self
            .config
            .lock()
            .map(|g| !g.onboarding_account_shown.unwrap_or(true))
            .unwrap_or(false);
        if !should_show {
            return false;
        }
        let _ = self.mutate_config(|next| {
            next.onboarding_account_shown = Some(true);
        });
        true
    }

    pub fn dismiss_welcome_cloud_guide(&self, app: &AppHandle) -> Result<SettingsSnapshot, String> {
        self.mutate_config(|next| {
            next.welcome_cloud_guide_dismissed = Some(true);
        })?;
        let snapshot = self.snapshot(app);
        let _ = app.emit(SETTINGS_CHANGED_EVENT, &snapshot);
        Ok(snapshot)
    }

    /// Marks the welcome cloud guide as dismissed silently (e.g. once the user signs in).
    pub fn mark_welcome_cloud_guide_dismissed_silent(&self, app: &AppHandle) {
        let needs_update = self
            .config
            .lock()
            .map(|g| {
                !g.welcome_cloud_guide_dismissed.unwrap_or(false)
                    || !g.onboarding_account_shown.unwrap_or(false)
            })
            .unwrap_or(false);
        if !needs_update {
            return;
        }
        if self
            .mutate_config(|next| {
                next.welcome_cloud_guide_dismissed = Some(true);
                next.onboarding_account_shown = Some(true);
            })
            .is_ok()
        {
            let snapshot = self.snapshot(app);
            let _ = app.emit(SETTINGS_CHANGED_EVENT, &snapshot);
        }
    }

    /// Returns the configuration directory used by this profile (isolated in dev / `DAYNOTE_PROFILE_DIR`).
    pub fn config_dir(&self) -> PathBuf {
        self.settings_path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."))
    }

    pub fn env_override_dir(&self) -> Option<&Path> {
        self.env_override_dir.as_deref()
    }

    pub fn default_notes_dir(&self) -> &Path {
        &self.default_notes_dir
    }

    pub fn shortcuts(&self) -> ShortcutConfig {
        self.config
            .lock()
            .map(|guard| guard.shortcuts.clone())
            .unwrap_or_default()
    }

    pub fn dock_hide_mode(&self) -> DockHideMode {
        self.config
            .lock()
            .ok()
            .and_then(|guard| guard.dock_hide_mode)
            .unwrap_or_default()
    }

    pub fn dock_strip_width(&self) -> u32 {
        self.config
            .lock()
            .ok()
            .and_then(|guard| guard.dock_strip_width)
            .map(clamp_dock_strip_width)
            .unwrap_or(DEFAULT_DOCK_STRIP_WIDTH)
    }

    pub fn dock_peek_width(&self) -> u32 {
        self.config
            .lock()
            .ok()
            .and_then(|guard| guard.dock_peek_width)
            .map(clamp_dock_peek_width)
            .unwrap_or(DEFAULT_DOCK_PEEK_WIDTH)
    }

    pub fn dock_handle_length(&self) -> u32 {
        self.config
            .lock()
            .ok()
            .and_then(|guard| guard.dock_handle_length)
            .map(clamp_dock_handle_length)
            .unwrap_or(DEFAULT_DOCK_HANDLE_LENGTH)
    }

    pub fn default_note_color(&self) -> NoteColor {
        self.config
            .lock()
            .ok()
            .and_then(|guard| guard.default_note_color)
            .unwrap_or(NoteColor::Yellow)
    }

    pub fn new_note_mode(&self) -> NewNoteMode {
        self.config
            .lock()
            .ok()
            .and_then(|guard| guard.new_note_mode)
            .unwrap_or_default()
    }

    pub fn document_content_width(&self) -> u32 {
        self.config
            .lock()
            .ok()
            .and_then(|guard| guard.document_content_width)
            .map(clamp_document_content_width)
            .unwrap_or(DEFAULT_DOCUMENT_CONTENT_WIDTH)
    }

    pub fn note_font_size(&self) -> u32 {
        self.config
            .lock()
            .ok()
            .and_then(|guard| guard.note_font_size)
            .map(clamp_note_font_size)
            .unwrap_or(DEFAULT_NOTE_FONT_SIZE)
    }

    pub fn document_font_size(&self) -> u32 {
        self.config
            .lock()
            .ok()
            .and_then(|guard| guard.document_font_size)
            .map(clamp_document_font_size)
            .unwrap_or(DEFAULT_DOCUMENT_FONT_SIZE)
    }

    #[cfg_attr(debug_assertions, allow(dead_code))]
    pub fn auto_check_updates(&self) -> bool {
        self.config
            .lock()
            .ok()
            .and_then(|guard| guard.auto_check_updates)
            .unwrap_or(true)
    }

    pub fn auto_download_updates(&self) -> bool {
        self.config
            .lock()
            .ok()
            .and_then(|guard| guard.auto_download_updates)
            .unwrap_or(false)
    }

    pub fn telemetry_enabled(&self) -> bool {
        self.config
            .lock()
            .ok()
            .and_then(|guard| guard.telemetry_enabled)
            .unwrap_or(true)
    }

    pub fn set_telemetry_enabled(
        &self,
        app: &AppHandle,
        enabled: bool,
    ) -> Result<SettingsSnapshot, String> {
        self.mutate_config(|next| {
            next.telemetry_enabled = Some(enabled);
        })?;
        let snapshot = self.snapshot(app);
        let _ = app.emit(SETTINGS_CHANGED_EVENT, &snapshot);
        Ok(snapshot)
    }

    pub fn notified_update_version(&self) -> Option<String> {
        self.config.lock().ok().and_then(|guard| {
            guard
                .notified_update_version
                .as_deref()
                .map(str::trim)
                .filter(|v| !v.is_empty())
                .map(ToString::to_string)
        })
    }

    pub fn skipped_update_version(&self) -> Option<String> {
        self.config.lock().ok().and_then(|guard| {
            guard
                .skipped_update_version
                .as_deref()
                .map(str::trim)
                .filter(|v| !v.is_empty())
                .map(ToString::to_string)
        })
    }

    pub fn set_auto_check_updates(
        &self,
        app: &AppHandle,
        enabled: bool,
    ) -> Result<SettingsSnapshot, String> {
        self.mutate_config(|next| {
            next.auto_check_updates = Some(enabled);
        })?;
        let snapshot = self.snapshot(app);
        let _ = app.emit(SETTINGS_CHANGED_EVENT, &snapshot);
        Ok(snapshot)
    }

    pub fn set_auto_download_updates(
        &self,
        app: &AppHandle,
        enabled: bool,
    ) -> Result<SettingsSnapshot, String> {
        self.mutate_config(|next| {
            next.auto_download_updates = Some(enabled);
        })?;
        let snapshot = self.snapshot(app);
        let _ = app.emit(SETTINGS_CHANGED_EVENT, &snapshot);
        Ok(snapshot)
    }

    pub fn record_notified_update_version(
        &self,
        app: &AppHandle,
        version: &str,
    ) -> Result<(), String> {
        let trimmed = version.trim();
        if trimmed.is_empty() {
            return Ok(());
        }
        let already_recorded = self
            .notified_update_version()
            .is_some_and(|existing| existing == trimmed);
        if already_recorded {
            return Ok(());
        }
        self.mutate_config(|next| {
            next.notified_update_version = Some(trimmed.to_string());
        })?;
        let snapshot = self.snapshot(app);
        let _ = app.emit(SETTINGS_CHANGED_EVENT, &snapshot);
        Ok(())
    }

    pub fn set_skipped_update_version(
        &self,
        app: &AppHandle,
        version: Option<String>,
    ) -> Result<SettingsSnapshot, String> {
        let normalized = version.and_then(|raw| {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_string())
            }
        });
        self.mutate_config(|next| {
            next.skipped_update_version = normalized;
        })?;
        let snapshot = self.snapshot(app);
        let _ = app.emit(SETTINGS_CHANGED_EVENT, &snapshot);
        crate::tray::emit_tray_refresh(app);
        Ok(snapshot)
    }

    pub fn clear_skipped_update_version_if_matches(&self, app: &AppHandle, version: &str) {
        let matches_skipped = self
            .skipped_update_version()
            .is_some_and(|existing| existing == version.trim());
        if matches_skipped {
            let _ = self.set_skipped_update_version(app, None);
        }
    }

    pub fn update_dock_hide_mode(
        &self,
        app: &AppHandle,
        mode: DockHideMode,
    ) -> Result<SettingsSnapshot, String> {
        self.mutate_config(|next| {
            next.dock_hide_mode = Some(mode);
        })?;

        if let Some(dock) = app.try_state::<crate::dock::DockManager>() {
            dock.set_hide_mode(app, mode);
        }

        let snapshot = self.snapshot(app);
        let _ = app.emit(SETTINGS_CHANGED_EVENT, &snapshot);
        Ok(snapshot)
    }

    pub fn update_dock_strip_width(
        &self,
        app: &AppHandle,
        width: u32,
    ) -> Result<SettingsSnapshot, String> {
        let clamped = clamp_dock_strip_width(width);
        self.mutate_config(|next| {
            next.dock_strip_width = Some(clamped);
        })?;

        if let Some(dock) = app.try_state::<crate::dock::DockManager>() {
            dock.set_strip_width_logical(app, clamped as f64);
        }

        let snapshot = self.snapshot(app);
        let _ = app.emit(SETTINGS_CHANGED_EVENT, &snapshot);
        Ok(snapshot)
    }

    pub fn update_dock_peek_width(
        &self,
        app: &AppHandle,
        width: u32,
    ) -> Result<SettingsSnapshot, String> {
        let clamped = clamp_dock_peek_width(width);
        self.mutate_config(|next| {
            next.dock_peek_width = Some(clamped);
        })?;

        if let Some(dock) = app.try_state::<crate::dock::DockManager>() {
            dock.set_peek_strip_logical(app, clamped as f64);
        }

        let snapshot = self.snapshot(app);
        let _ = app.emit(SETTINGS_CHANGED_EVENT, &snapshot);
        Ok(snapshot)
    }

    pub fn update_dock_handle_length(
        &self,
        app: &AppHandle,
        length: u32,
    ) -> Result<SettingsSnapshot, String> {
        let clamped = clamp_dock_handle_length(length);
        self.mutate_config(|next| {
            next.dock_handle_length = Some(clamped);
        })?;

        if let Some(dock) = app.try_state::<crate::dock::DockManager>() {
            dock.set_handle_length(app, clamped as f64);
        }

        let snapshot = self.snapshot(app);
        let _ = app.emit(SETTINGS_CHANGED_EVENT, &snapshot);
        Ok(snapshot)
    }

    pub fn update_default_note_color(
        &self,
        app: &AppHandle,
        color: NoteColor,
    ) -> Result<SettingsSnapshot, String> {
        self.mutate_config(|next| {
            next.default_note_color = Some(color);
        })?;

        let snapshot = self.snapshot(app);
        let _ = app.emit(SETTINGS_CHANGED_EVENT, &snapshot);
        Ok(snapshot)
    }

    pub fn update_new_note_mode(
        &self,
        app: &AppHandle,
        mode: NewNoteMode,
    ) -> Result<SettingsSnapshot, String> {
        self.mutate_config(|next| {
            next.new_note_mode = Some(mode);
        })?;

        let snapshot = self.snapshot(app);
        let _ = app.emit(SETTINGS_CHANGED_EVENT, &snapshot);
        Ok(snapshot)
    }

    pub fn update_document_content_width(
        &self,
        app: &AppHandle,
        width: u32,
    ) -> Result<SettingsSnapshot, String> {
        let clamped = clamp_document_content_width(width);
        self.mutate_config(|next| {
            next.document_content_width = Some(clamped);
        })?;

        let snapshot = self.snapshot(app);
        let _ = app.emit(SETTINGS_CHANGED_EVENT, &snapshot);
        Ok(snapshot)
    }

    pub fn update_note_font_size(
        &self,
        app: &AppHandle,
        size: u32,
    ) -> Result<SettingsSnapshot, String> {
        let clamped = clamp_note_font_size(size);
        self.mutate_config(|next| {
            next.note_font_size = Some(clamped);
        })?;

        let snapshot = self.snapshot(app);
        let _ = app.emit(SETTINGS_CHANGED_EVENT, &snapshot);
        Ok(snapshot)
    }

    pub fn update_document_font_size(
        &self,
        app: &AppHandle,
        size: u32,
    ) -> Result<SettingsSnapshot, String> {
        let clamped = clamp_document_font_size(size);
        self.mutate_config(|next| {
            next.document_font_size = Some(clamped);
        })?;

        let snapshot = self.snapshot(app);
        let _ = app.emit(SETTINGS_CHANGED_EVENT, &snapshot);
        Ok(snapshot)
    }

    pub fn update_language(
        &self,
        app: &AppHandle,
        language: AppLanguage,
    ) -> Result<SettingsSnapshot, String> {
        self.mutate_config(|next| {
            next.language = Some(language);
        })?;

        let resolved = crate::i18n::resolve_language(language);
        crate::i18n::set_current_language(resolved);
        if let Some(sync) = app.try_state::<crate::sync::SyncManager>() {
            sync.sync_region_with_language(app, resolved);
        }

        crate::tray::refresh_tray_tooltip(app);
        if let Some(win) = app.get_webview_window(SETTINGS_WINDOW_LABEL) {
            let _ = win.set_title(crate::i18n::settings_window_title(resolved));
        }
        if let Some(win) = app.get_webview_window(crate::cheatsheet::CHEATSHEET_WINDOW_LABEL) {
            let _ = win.set_title(crate::i18n::cheatsheet_window_title(resolved));
        }
        if let Some(win) = app.get_webview_window(crate::updater::UPDATER_WINDOW_LABEL) {
            let _ = win.set_title(crate::i18n::updater_window_title(resolved));
        }

        let snapshot = self.snapshot(app);
        let _ = app.emit(SETTINGS_CHANGED_EVENT, &snapshot);
        crate::tray::emit_tray_refresh(app);
        Ok(snapshot)
    }

    pub fn resolve_notes_dir(&self) -> PathBuf {
        let configured = self.config.lock().ok().and_then(|guard| {
            guard
                .notes_dir
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(PathBuf::from)
        });
        resolve_notes_dir(
            self.env_override_dir.as_deref(),
            configured.as_deref(),
            &self.default_notes_dir,
        )
    }

    fn mutate_config<F>(&self, mutate: F) -> Result<(), String>
    where
        F: FnOnce(&mut PersistedSettings),
    {
        let mut guard = self.config.lock().map_err(|e| e.to_string())?;
        let mut next = guard.clone();
        mutate(&mut next);
        let json = serde_json::to_string_pretty(&next).map_err(|e| e.to_string())?;
        atomic_write_text(&self.settings_path, &json)?;
        *guard = next;
        Ok(())
    }

    /// Persists the custom notes directory preference (`None` restores the default directory).
    pub fn set_notes_dir_setting(&self, notes_dir: Option<String>) -> Result<(), String> {
        let normalized = notes_dir.and_then(|raw| {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_string())
            }
        });
        self.mutate_config(|next| {
            next.notes_dir = normalized;
        })
    }

    fn save_shortcuts_setting(&self, shortcuts: ShortcutConfig) -> Result<(), String> {
        self.mutate_config(|next| {
            next.shortcuts = shortcuts;
        })
    }

    pub fn snapshot(&self, app: &AppHandle) -> SettingsSnapshot {
        let config = self.config.lock().map(|g| g.clone()).unwrap_or_default();
        let configured = config
            .notes_dir
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(PathBuf::from);
        let resolved = resolve_notes_dir(
            self.env_override_dir.as_deref(),
            configured.as_deref(),
            &self.default_notes_dir,
        );
        let is_custom_notes_dir = resolved != self.default_notes_dir;
        let env_override_dir = self
            .env_override_dir
            .as_ref()
            .map(|path| path.to_string_lossy().to_string());

        let (autostart_supported, autostart_mode, autostart_note, autostart_enabled) =
            if self.dev_isolated {
                (
                    true,
                    AutostartMode::Registry,
                    Some(crate::i18n::dev_autostart_note().to_string()),
                    config.dev_autostart_enabled.unwrap_or(false),
                )
            } else if crate::platform::is_packaged_msix() {
                (
                    false,
                    AutostartMode::Msix,
                    Some(crate::i18n::msix_autostart_note().to_string()),
                    false,
                )
            } else {
                #[cfg(not(any(target_os = "android", target_os = "ios")))]
                let enabled = app.autolaunch().is_enabled().unwrap_or(false);
                #[cfg(any(target_os = "android", target_os = "ios"))]
                let enabled = false;
                (
                    cfg!(not(any(target_os = "android", target_os = "ios"))),
                    AutostartMode::Registry,
                    None,
                    enabled,
                )
            };

        SettingsSnapshot {
            notes_dir: resolved.to_string_lossy().to_string(),
            default_notes_dir: self.default_notes_dir.to_string_lossy().to_string(),
            is_custom_notes_dir,
            env_override_dir,
            autostart_enabled,
            autostart_supported,
            autostart_mode,
            autostart_note,
            shortcuts: config.shortcuts,
            shortcut_status: self
                .status
                .lock()
                .map(|g| g.to_registration_status())
                .unwrap_or_default(),
            dock_hide_mode: config.dock_hide_mode.unwrap_or_default(),
            dock_strip_width: config
                .dock_strip_width
                .map(clamp_dock_strip_width)
                .unwrap_or(DEFAULT_DOCK_STRIP_WIDTH),
            dock_peek_width: config
                .dock_peek_width
                .map(clamp_dock_peek_width)
                .unwrap_or(DEFAULT_DOCK_PEEK_WIDTH),
            dock_handle_length: config
                .dock_handle_length
                .map(clamp_dock_handle_length)
                .unwrap_or(DEFAULT_DOCK_HANDLE_LENGTH),
            default_note_color: config.default_note_color.unwrap_or(NoteColor::Yellow),
            new_note_mode: config.new_note_mode.unwrap_or_default(),
            document_content_width: config
                .document_content_width
                .map(clamp_document_content_width)
                .unwrap_or(DEFAULT_DOCUMENT_CONTENT_WIDTH),
            note_font_size: config
                .note_font_size
                .map(clamp_note_font_size)
                .unwrap_or(DEFAULT_NOTE_FONT_SIZE),
            document_font_size: config
                .document_font_size
                .map(clamp_document_font_size)
                .unwrap_or(DEFAULT_DOCUMENT_FONT_SIZE),
            language: config.language.unwrap_or_default(),
            resolved_language: crate::i18n::resolve_language(config.language.unwrap_or_default()),
            auto_check_updates: config.auto_check_updates.unwrap_or(true),
            auto_download_updates: config.auto_download_updates.unwrap_or(false),
            notified_update_version: config
                .notified_update_version
                .as_deref()
                .map(str::trim)
                .filter(|v| !v.is_empty())
                .map(ToString::to_string),
            skipped_update_version: config
                .skipped_update_version
                .as_deref()
                .map(str::trim)
                .filter(|v| !v.is_empty())
                .map(ToString::to_string),
            welcome_cloud_guide_dismissed: config.welcome_cloud_guide_dismissed.unwrap_or(true),
            telemetry_enabled: config.telemetry_enabled.unwrap_or(true),
            corrupt_settings_notice: self.corrupt_backup_file.as_ref().map(|backup| {
                if crate::i18n::is_en() {
                    format!(
                        "Settings file was corrupted and reset to defaults (backup saved as {backup})."
                    )
                } else {
                    format!(
                        "设置文件已损坏并恢复默认设置（原文件已备份为 {backup}）。"
                    )
                }
            }),
        }
    }

    /// Enables launch-at-startup once on first non-MSIX resident launch so new installs
    /// default to autostart ON, while respecting any subsequent manual disable by the user.
    pub fn ensure_default_autostart(&self, app: &AppHandle) {
        if self.dev_isolated || crate::platform::is_packaged_msix() {
            return;
        }
        let already_initialized = self
            .config
            .lock()
            .map(|guard| guard.autostart_initialized)
            .unwrap_or(true);
        if already_initialized {
            return;
        }

        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        {
            let manager = app.autolaunch();
            if !manager.is_enabled().unwrap_or(false) {
                if let Err(err) = manager.enable() {
                    eprintln!("[DayNote] warn: failed to enable default launch at startup: {err}");
                }
            }
        }
        #[cfg(any(target_os = "android", target_os = "ios"))]
        {
            let _ = app;
        }

        if let Err(err) = self.mutate_config(|next| {
            next.autostart_initialized = true;
        }) {
            eprintln!("[DayNote] warn: failed to persist autostart_initialized: {err}");
        }
    }

    pub fn set_autostart_enabled(&self, app: &AppHandle, enabled: bool) -> Result<(), String> {
        if self.dev_isolated {
            return self.mutate_config(|next| {
                next.dev_autostart_enabled = Some(enabled);
                next.autostart_initialized = true;
            });
        }
        if crate::platform::is_packaged_msix() {
            // MSIX packaged apps must not write the virtualized Run registry key.
            return Ok(());
        }
        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        {
            let manager = app.autolaunch();
            if enabled {
                manager.enable().map_err(|e| {
                    format!(
                        "{}: {e}",
                        crate::i18n::pick("开启开机自启失败", "Failed to enable launch at startup")
                    )
                })?;
            } else {
                manager.disable().map_err(|e| {
                    format!(
                        "{}: {e}",
                        crate::i18n::pick("关闭开机自启失败", "Failed to disable launch at startup")
                    )
                })?;
            }
        }
        #[cfg(any(target_os = "android", target_os = "ios"))]
        {
            let _ = (app, enabled);
        }
        let _ = self.mutate_config(|next| {
            next.autostart_initialized = true;
        });
        Ok(())
    }

    pub fn action_for_shortcut(&self, shortcut: &Shortcut) -> Option<ShortcutAction> {
        self.registered
            .lock()
            .ok()
            .and_then(|guard| guard.get(shortcut).copied())
    }

    /// Registers all configured global shortcuts, recording per-action conflicts without
    /// aborting application startup.
    pub fn register_configured_shortcuts(&self, app: &AppHandle) {
        let shortcuts = self.shortcuts();

        if let Ok(mut guard) = self.registered.lock() {
            for shortcut in guard.keys().copied().collect::<Vec<_>>() {
                let _ = app.global_shortcut().unregister(shortcut);
            }
            guard.clear();
        }

        let mut next_map: HashMap<Shortcut, ShortcutAction> = HashMap::new();
        let mut next_status = ShortcutConflictState::default();

        for action in ShortcutAction::ALL {
            let Some(raw) = shortcuts
                .get(action)
                .map(str::trim)
                .filter(|value| !value.is_empty())
            else {
                continue;
            };
            let parsed = match raw.parse::<Shortcut>() {
                Ok(shortcut) => shortcut,
                Err(_) => {
                    next_status.set(action, Some(ShortcutConflictKind::Invalid));
                    continue;
                }
            };
            if next_map.contains_key(&parsed) {
                next_status.set(action, Some(ShortcutConflictKind::Duplicate));
                continue;
            }
            match app.global_shortcut().register(parsed) {
                Ok(()) => {
                    next_map.insert(parsed, action);
                }
                Err(_) => {
                    next_status.set(action, Some(ShortcutConflictKind::Occupied));
                }
            }
        }

        if let Ok(mut guard) = self.registered.lock() {
            *guard = next_map;
        }
        if let Ok(mut guard) = self.status.lock() {
            *guard = next_status;
        }
    }

    pub fn check_shortcut_availability(
        &self,
        app: &AppHandle,
        action: ShortcutAction,
        shortcut: &str,
    ) -> ShortcutCheckResult {
        let raw = shortcut.trim();
        if raw.is_empty() {
            return ShortcutCheckResult::unavailable(crate::i18n::conflict_invalid());
        }
        let parsed = match raw.parse::<Shortcut>() {
            Ok(parsed) => parsed,
            Err(_) => return ShortcutCheckResult::unavailable(crate::i18n::conflict_invalid()),
        };

        let current = self.shortcuts();
        for other in ShortcutAction::ALL {
            if other == action {
                continue;
            }
            let Some(other_raw) = current
                .get(other)
                .map(str::trim)
                .filter(|value| !value.is_empty())
            else {
                continue;
            };
            if let Ok(other_parsed) = other_raw.parse::<Shortcut>() {
                if other_parsed == parsed {
                    return ShortcutCheckResult::unavailable(crate::i18n::conflict_duplicate());
                }
            }
        }

        let already_active_for_action = self
            .registered
            .lock()
            .ok()
            .and_then(|guard| guard.get(&parsed).copied())
            == Some(action)
            && self
                .status
                .lock()
                .ok()
                .map(|guard| guard.get(action).is_none())
                .unwrap_or(false);
        if already_active_for_action {
            return ShortcutCheckResult::available();
        }

        match app.global_shortcut().register(parsed) {
            Ok(()) => {
                let _ = app.global_shortcut().unregister(parsed);
                ShortcutCheckResult::available()
            }
            Err(_) => ShortcutCheckResult::unavailable(crate::i18n::conflict_occupied()),
        }
    }

    fn restore_old_shortcuts(
        &self,
        app: &AppHandle,
        old_registered: &[(Shortcut, ShortcutAction)],
        old_status: &ShortcutConflictState,
    ) {
        let mut restored_map: HashMap<Shortcut, ShortcutAction> = HashMap::new();
        let mut restored_status = old_status.clone();
        for (shortcut, action) in old_registered {
            match app.global_shortcut().register(*shortcut) {
                Ok(()) => {
                    restored_map.insert(*shortcut, *action);
                    restored_status.set(*action, None);
                }
                Err(_) => {
                    restored_status.set(*action, Some(ShortcutConflictKind::Occupied));
                }
            }
        }
        if let Ok(mut guard) = self.registered.lock() {
            *guard = restored_map;
        }
        if let Ok(mut guard) = self.status.lock() {
            *guard = restored_status;
        }
    }

    pub fn update_shortcuts(
        &self,
        app: &AppHandle,
        next: ShortcutConfig,
    ) -> Result<SettingsSnapshot, String> {
        let next = normalize_shortcut_config(next);

        for action in ShortcutAction::ALL {
            if let Some(raw) = next.get(action) {
                if raw.parse::<Shortcut>().is_err() {
                    return Err(crate::i18n::conflict_invalid().to_string());
                }
            }
        }
        if has_duplicate_shortcuts(&next) {
            return Err(crate::i18n::update_duplicate_error().to_string());
        }

        let old_shortcuts = self.shortcuts();
        let old_registered: Vec<(Shortcut, ShortcutAction)> = self
            .registered
            .lock()
            .map(|guard| guard.iter().map(|(shortcut, action)| (*shortcut, *action)).collect())
            .unwrap_or_default();
        let old_status = self
            .status
            .lock()
            .map(|guard| guard.clone())
            .unwrap_or_default();

        for (shortcut, _) in &old_registered {
            let _ = app.global_shortcut().unregister(*shortcut);
        }

        let mut new_map: HashMap<Shortcut, ShortcutAction> = HashMap::new();
        let mut new_status = ShortcutConflictState::default();
        let mut newly_registered: Vec<Shortcut> = Vec::new();
        let mut failure: Option<String> = None;

        for action in ShortcutAction::ALL {
            let Some(raw) = next.get(action) else {
                continue;
            };
            let parsed = raw
                .parse::<Shortcut>()
                .map_err(|_| crate::i18n::conflict_invalid().to_string())?;
            let unchanged_and_previously_conflicted =
                old_status.get(action).is_some()
                    && old_shortcuts
                        .get(action)
                        .and_then(|s| s.parse::<Shortcut>().ok())
                        == Some(parsed);
            match app.global_shortcut().register(parsed) {
                Ok(()) => {
                    new_map.insert(parsed, action);
                    newly_registered.push(parsed);
                }
                Err(_) if unchanged_and_previously_conflicted => {
                    new_status.set(action, Some(ShortcutConflictKind::Occupied));
                }
                Err(_) => {
                    failure = Some(crate::i18n::shortcut_occupied_error(raw));
                    break;
                }
            }
        }

        if let Some(error) = failure {
            for shortcut in &newly_registered {
                let _ = app.global_shortcut().unregister(*shortcut);
            }
            self.restore_old_shortcuts(app, &old_registered, &old_status);
            return Err(error);
        }

        if let Err(save_error) = self.save_shortcuts_setting(next.clone()) {
            for shortcut in &newly_registered {
                let _ = app.global_shortcut().unregister(*shortcut);
            }
            self.restore_old_shortcuts(app, &old_registered, &old_status);
            return Err(save_error);
        }

        if let Ok(mut guard) = self.registered.lock() {
            *guard = new_map;
        }
        if let Ok(mut guard) = self.status.lock() {
            *guard = new_status;
        }

        let snapshot = self.snapshot(app);
        let _ = app.emit(SETTINGS_CHANGED_EVENT, &snapshot);
        crate::tray::emit_tray_refresh(app);
        Ok(snapshot)
    }
}

pub fn register_configured_shortcuts(app: &AppHandle) {
    let Some(manager) = app.try_state::<SettingsManager>() else {
        return;
    };
    manager.register_configured_shortcuts(app);
    let snapshot = manager.snapshot(app);
    let _ = app.emit(SETTINGS_CHANGED_EVENT, &snapshot);
}

pub fn current_shortcuts(app: &AppHandle) -> ShortcutConfig {
    app.try_state::<SettingsManager>()
        .map(|manager| manager.shortcuts())
        .unwrap_or_default()
}

pub fn current_dock_hide_mode(app: &AppHandle) -> DockHideMode {
    app.try_state::<SettingsManager>()
        .map(|manager| manager.dock_hide_mode())
        .unwrap_or_default()
}

pub fn current_dock_strip_width(app: &AppHandle) -> u32 {
    app.try_state::<SettingsManager>()
        .map(|manager| manager.dock_strip_width())
        .unwrap_or(DEFAULT_DOCK_STRIP_WIDTH)
}

pub fn current_dock_peek_width(app: &AppHandle) -> u32 {
    app.try_state::<SettingsManager>()
        .map(|manager| manager.dock_peek_width())
        .unwrap_or(DEFAULT_DOCK_PEEK_WIDTH)
}

pub fn current_dock_handle_length(app: &AppHandle) -> u32 {
    app.try_state::<SettingsManager>()
        .map(|manager| manager.dock_handle_length())
        .unwrap_or(DEFAULT_DOCK_HANDLE_LENGTH)
}

pub fn current_document_content_width(app: &AppHandle) -> u32 {
    app.try_state::<SettingsManager>()
        .map(|manager| manager.document_content_width())
        .unwrap_or(DEFAULT_DOCUMENT_CONTENT_WIDTH)
}

pub fn current_note_font_size(app: &AppHandle) -> u32 {
    app.try_state::<SettingsManager>()
        .map(|manager| manager.note_font_size())
        .unwrap_or(DEFAULT_NOTE_FONT_SIZE)
}

pub fn current_document_font_size(app: &AppHandle) -> u32 {
    app.try_state::<SettingsManager>()
        .map(|manager| manager.document_font_size())
        .unwrap_or(DEFAULT_DOCUMENT_FONT_SIZE)
}

fn sanitize_settings_section(section: Option<&str>) -> Option<&'static str> {
    match section.map(str::trim) {
        Some("account") => Some("account"),
        Some("mcp") => Some("mcp"),
        Some("general") => Some("general"),
        Some("note") => Some("note"),
        Some("dock") => Some("dock"),
        Some("keys") => Some("keys"),
        Some("about") => Some("about"),
        _ => None,
    }
}

pub fn open_settings_window(app: &AppHandle) -> Result<(), String> {
    open_settings_window_at(app, None)
}

pub fn open_settings_window_at(
    app: &AppHandle,
    initial_section: Option<&str>,
) -> Result<(), String> {
    open_settings_window_with_offset(app, initial_section, false)
}

/// Opens the Settings window at the Account section in a staggered offset position so the
/// welcome sticky note remains visible alongside it on first install.
pub fn open_settings_window_onboarding(app: &AppHandle) -> Result<(), String> {
    open_settings_window_with_offset(app, Some("account"), true)
}

fn open_settings_window_with_offset(
    app: &AppHandle,
    initial_section: Option<&str>,
    stagger_for_onboarding: bool,
) -> Result<(), String> {
    let section = sanitize_settings_section(initial_section);
    if let Some(window) = app.get_webview_window(SETTINGS_WINDOW_LABEL) {
        crate::utility_reveal::focus_existing_utility_window(&window);
        if let Some(sec) = section {
            let _ = app.emit("daynote://settings-select-section", sec);
        }
        return Ok(());
    }
    crate::utility_reveal::clear_pending(SETTINGS_WINDOW_LABEL);

    let win10_frame = crate::platform::uses_css_rounded_frame();
    let pad = if win10_frame {
        crate::platform::WIN10_POPUP_SHADOW_PAD
    } else {
        0.0
    };
    let mut url = if win10_frame {
        "index.html?view=settings&frame=win10".to_string()
    } else {
        "index.html?view=settings".to_string()
    };
    if let Some(sec) = section {
        url.push_str("&section=");
        url.push_str(sec);
    }
    if stagger_for_onboarding {
        url.push_str("&onboarding=1");
    }

    let pending_gen = crate::utility_reveal::mark_pending(SETTINGS_WINDOW_LABEL);
    let win_w = 720.0 + 2.0 * pad;
    let win_h = 560.0 + 2.0 * pad;
    let mut builder = crate::windows::webview_window_builder(
        app,
        SETTINGS_WINDOW_LABEL,
        WebviewUrl::App(url.into()),
    )
    .title(crate::i18n::settings_window_title(crate::i18n::current_language()))
    .visible(false)
    .inner_size(win_w, win_h)
    .min_inner_size(640.0 + 2.0 * pad, 480.0 + 2.0 * pad)
    .decorations(false)
    .resizable(true)
    .maximizable(false);

    if stagger_for_onboarding {
        let mut positioned = false;
        if let Ok(Some(monitor)) = app.primary_monitor() {
            let scale = monitor.scale_factor();
            let work = monitor.work_area();
            let work_x = work.position.x as f64 / scale;
            let work_y = work.position.y as f64 / scale;
            let work_w = work.size.width as f64 / scale;
            let work_h = work.size.height as f64 / scale;
            // Shift slightly right of center so the default welcome sticky note stays visible on the left.
            let target_x = (work_x + (work_w - win_w) * 0.65)
                .clamp(work_x + 24.0, (work_x + work_w - win_w - 24.0).max(work_x + 24.0));
            let target_y = (work_y + (work_h - win_h) * 0.52)
                .clamp(work_y + 24.0, (work_y + work_h - win_h - 24.0).max(work_y + 24.0));
            builder = builder.position(target_x, target_y);
            positioned = true;
        }
        if !positioned {
            builder = builder.center();
        }
    } else {
        builder = builder.center();
    }
    builder = if win10_frame {
        builder
            .transparent(true)
            .shadow(false)
            .background_color(Color(0, 0, 0, 0))
    } else {
        builder
            .shadow(true)
            .background_color(Color(0xFC, 0xF6, 0xCE, 0xFF))
    };
    let window = match builder.build() {
        Ok(win) => win,
        Err(error) => {
            crate::utility_reveal::clear_pending(SETTINGS_WINDOW_LABEL);
            return Err(error.to_string());
        }
    };

    if !win10_frame {
        crate::platform::apply_rounded_window_corners(&window);
    }
    crate::utility_reveal::attach_and_schedule_fallback(app, &window, pending_gen);
    Ok(())
}

pub fn close_settings_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(SETTINGS_WINDOW_LABEL) {
        let _ = window.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_shortcut_config_matches_frontend_contract() {
        let config = ShortcutConfig::default();
        assert_eq!(
            config.new_note.as_deref(),
            Some("CommandOrControl+Alt+N")
        );
        assert_eq!(config.show_all.as_deref(), Some("CommandOrControl+Alt+S"));
        assert_eq!(config.hide_all, None);
        assert_eq!(
            config.cheat_sheet.as_deref(),
            Some("CommandOrControl+Alt+Slash")
        );

        let value = serde_json::to_value(&config).expect("serialize shortcut config");
        assert_eq!(
            value,
            serde_json::json!({
                "newNote": "CommandOrControl+Alt+N",
                "showAll": "CommandOrControl+Alt+S",
                "hideAll": null,
                "cheatSheet": "CommandOrControl+Alt+Slash"
            })
        );
    }

    #[test]
    fn settings_snapshot_serializes_exact_camel_case_fields() {
        let snapshot = SettingsSnapshot {
            notes_dir: "C:/notes".to_string(),
            default_notes_dir: "C:/default/notes".to_string(),
            is_custom_notes_dir: true,
            env_override_dir: None,
            autostart_enabled: false,
            autostart_supported: true,
            autostart_mode: AutostartMode::Registry,
            autostart_note: None,
            shortcuts: ShortcutConfig::default(),
            shortcut_status: ShortcutRegistrationStatus {
                new_note_conflict: Some("occupied".to_string()),
                show_all_conflict: None,
                hide_all_conflict: None,
                cheat_sheet_conflict: None,
            },
            dock_hide_mode: DockHideMode::Strip,
            dock_strip_width: DEFAULT_DOCK_STRIP_WIDTH,
            dock_peek_width: DEFAULT_DOCK_PEEK_WIDTH,
            dock_handle_length: DEFAULT_DOCK_HANDLE_LENGTH,
            default_note_color: NoteColor::Mint,
            new_note_mode: NewNoteMode::Tab,
            document_content_width: DEFAULT_DOCUMENT_CONTENT_WIDTH,
            note_font_size: DEFAULT_NOTE_FONT_SIZE,
            document_font_size: DEFAULT_DOCUMENT_FONT_SIZE,
            language: AppLanguage::System,
            resolved_language: ResolvedLanguage::En,
            auto_check_updates: true,
            auto_download_updates: false,
            notified_update_version: Some("0.2.4".to_string()),
            skipped_update_version: Some("0.2.3".to_string()),
            welcome_cloud_guide_dismissed: true,
            telemetry_enabled: true,
            corrupt_settings_notice: None,
        };
        let value = serde_json::to_value(&snapshot).expect("serialize settings snapshot");
        assert_eq!(value["notesDir"], "C:/notes");
        assert_eq!(value["defaultNotesDir"], "C:/default/notes");
        assert_eq!(value["isCustomNotesDir"], true);
        assert!(value.get("envOverrideDir").is_some());
        assert_eq!(value["autostartEnabled"], false);
        assert_eq!(value["autostartSupported"], true);
        assert_eq!(value["autostartMode"], "registry");
        assert!(value.get("autostartNote").is_some());
        assert_eq!(value["shortcutStatus"]["newNoteConflict"], "occupied");
        assert!(value["shortcutStatus"].get("showAllConflict").is_some());
        assert!(value["shortcutStatus"].get("hideAllConflict").is_some());
        assert!(value["shortcutStatus"].get("cheatSheetConflict").is_some());
        assert_eq!(value["dockHideMode"], "strip");
        assert_eq!(value["dockStripWidth"], DEFAULT_DOCK_STRIP_WIDTH);
        assert_eq!(value["dockPeekWidth"], DEFAULT_DOCK_PEEK_WIDTH);
        assert_eq!(value["dockHandleLength"], DEFAULT_DOCK_HANDLE_LENGTH);
        assert_eq!(value["defaultNoteColor"], "mint");
        assert_eq!(value["newNoteMode"], "tab");
        assert_eq!(value["documentContentWidth"], DEFAULT_DOCUMENT_CONTENT_WIDTH);
        assert_eq!(value["noteFontSize"], DEFAULT_NOTE_FONT_SIZE);
        assert_eq!(value["documentFontSize"], DEFAULT_DOCUMENT_FONT_SIZE);
        assert_eq!(value["language"], "system");
        assert_eq!(value["resolvedLanguage"], "en");
        assert_eq!(value["autoCheckUpdates"], true);
        assert_eq!(value["autoDownloadUpdates"], false);
        assert_eq!(value["notifiedUpdateVersion"], "0.2.4");
        assert_eq!(value["skippedUpdateVersion"], "0.2.3");
    }

    #[test]
    fn notes_dir_resolution_prefers_env_then_custom_then_default() {
        let default = PathBuf::from("/default/notes");
        let custom = PathBuf::from("/custom/notes");
        let env_dir = PathBuf::from("/env/notes");

        assert_eq!(
            resolve_notes_dir(Some(&env_dir), Some(&custom), &default),
            env_dir
        );
        assert_eq!(resolve_notes_dir(None, Some(&custom), &default), custom);
        assert_eq!(resolve_notes_dir(None, None, &default), default);
    }

    #[test]
    fn duplicate_detection_handles_raw_and_parsed_aliases() {
        let same_raw = ShortcutConfig {
            new_note: Some("Ctrl+Alt+N".to_string()),
            show_all: Some(" ctrl+alt+n ".to_string()),
            hide_all: None,
            cheat_sheet: None,
        };
        assert!(has_duplicate_shortcuts(&same_raw));

        let alias_order = ShortcutConfig {
            new_note: Some("Ctrl+Alt+N".to_string()),
            show_all: Some("Alt+Ctrl+N".to_string()),
            hide_all: None,
            cheat_sheet: None,
        };
        assert!(has_duplicate_shortcuts(&alias_order));

        let distinct = ShortcutConfig {
            new_note: Some("Ctrl+Alt+N".to_string()),
            show_all: Some("Ctrl+Alt+S".to_string()),
            hide_all: None,
            cheat_sheet: Some("Ctrl+Alt+Slash".to_string()),
        };
        assert!(!has_duplicate_shortcuts(&distinct));
    }

    #[test]
    fn shortcut_action_serialization_matches_frontend() {
        assert_eq!(
            serde_json::to_value(ShortcutAction::NewNote).unwrap(),
            serde_json::json!("newNote")
        );
        assert_eq!(
            serde_json::to_value(ShortcutAction::ShowAll).unwrap(),
            serde_json::json!("showAll")
        );
        assert_eq!(
            serde_json::to_value(ShortcutAction::HideAll).unwrap(),
            serde_json::json!("hideAll")
        );
        assert_eq!(
            serde_json::to_value(ShortcutAction::CheatSheet).unwrap(),
            serde_json::json!("cheatSheet")
        );
        let result = ShortcutCheckResult::unavailable("invalid shortcut");
        assert_eq!(
            serde_json::to_value(&result).unwrap(),
            serde_json::json!({
                "available": false,
                "conflictReason": "invalid shortcut"
            })
        );

        let mut conflict_state = ShortcutConflictState::default();
        conflict_state.set(ShortcutAction::NewNote, Some(ShortcutConflictKind::Occupied));
        assert_eq!(
            conflict_state
                .to_registration_status_for(ResolvedLanguage::ZhCn)
                .new_note_conflict
                .as_deref(),
            Some("该快捷键已被系统或其他程序占用，请更换")
        );
        assert_eq!(
            conflict_state
                .to_registration_status_for(ResolvedLanguage::En)
                .new_note_conflict
                .as_deref(),
            Some("This shortcut is already in use by the system or another app")
        );
    }

    #[test]
    fn persisted_settings_round_trip_and_atomic_write() {
        let unique = format!(
            "daynote-settings-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        );
        let dir = std::env::temp_dir().join(unique);
        let path = dir.join("settings.json");
        let persisted = PersistedSettings {
            notes_dir: Some("/custom/notes".to_string()),
            shortcuts: ShortcutConfig {
                new_note: Some("Ctrl+Alt+N".to_string()),
                show_all: None,
                hide_all: Some("Ctrl+Alt+H".to_string()),
                cheat_sheet: Some("Ctrl+Alt+Slash".to_string()),
            },
            dev_autostart_enabled: None,
            autostart_initialized: true,
            dock_hide_mode: Some(DockHideMode::Tag),
            dock_strip_width: Some(14),
            dock_peek_width: Some(12),
            dock_handle_length: Some(80),
            default_note_color: Some(NoteColor::Sky),
            new_note_mode: Some(NewNoteMode::Tab),
            document_content_width: Some(920),
            note_font_size: Some(16),
            document_font_size: Some(18),
            language: Some(AppLanguage::En),
            auto_check_updates: Some(false),
            auto_download_updates: Some(true),
            notified_update_version: Some("0.2.5".to_string()),
            skipped_update_version: Some("0.2.4".to_string()),
            onboarding_account_shown: Some(true),
            welcome_cloud_guide_dismissed: Some(false),
            telemetry_enabled: Some(false),
        };
        let json = serde_json::to_string_pretty(&persisted).unwrap();
        atomic_write_text(&path, &json).expect("atomic write settings");
        assert!(!path.with_extension("json.tmp").exists());
        let (loaded, corrupt_notice) = load_persisted_settings(&path);
        assert!(corrupt_notice.is_none());
        assert_eq!(loaded.notes_dir.as_deref(), Some("/custom/notes"));
        assert_eq!(loaded.shortcuts, persisted.shortcuts);
        assert!(loaded.autostart_initialized);
        assert_eq!(loaded.dock_hide_mode, Some(DockHideMode::Tag));
        assert_eq!(loaded.dock_strip_width, Some(14));
        assert_eq!(loaded.dock_peek_width, Some(12));
        assert_eq!(loaded.dock_handle_length, Some(80));
        assert_eq!(loaded.default_note_color, Some(NoteColor::Sky));
        assert_eq!(loaded.new_note_mode, Some(NewNoteMode::Tab));
        assert_eq!(loaded.document_content_width, Some(920));
        assert_eq!(loaded.note_font_size, Some(16));
        assert_eq!(loaded.document_font_size, Some(18));
        assert_eq!(loaded.language, Some(AppLanguage::En));
        assert_eq!(loaded.auto_check_updates, Some(false));
        assert_eq!(loaded.auto_download_updates, Some(true));
        assert_eq!(loaded.notified_update_version.as_deref(), Some("0.2.5"));
        assert_eq!(loaded.skipped_update_version.as_deref(), Some("0.2.4"));
        assert_eq!(clamp_dock_strip_width(0), MIN_DOCK_STRIP_WIDTH);
        assert_eq!(clamp_dock_strip_width(99), MAX_DOCK_STRIP_WIDTH);
        assert_eq!(clamp_dock_peek_width(1), MIN_DOCK_PEEK_WIDTH);
        assert_eq!(clamp_dock_peek_width(20), MAX_DOCK_PEEK_WIDTH);
        assert_eq!(clamp_dock_handle_length(10), MIN_DOCK_HANDLE_LENGTH);
        assert_eq!(clamp_dock_handle_length(999), MAX_DOCK_HANDLE_LENGTH);
        assert_eq!(
            clamp_document_content_width(100),
            MIN_DOCUMENT_CONTENT_WIDTH
        );
        assert_eq!(
            clamp_document_content_width(9999),
            MAX_DOCUMENT_CONTENT_WIDTH
        );
        assert_eq!(clamp_note_font_size(4), MIN_NOTE_FONT_SIZE);
        assert_eq!(clamp_note_font_size(99), MAX_NOTE_FONT_SIZE);
        assert_eq!(clamp_document_font_size(4), MIN_DOCUMENT_FONT_SIZE);
        assert_eq!(clamp_document_font_size(99), MAX_DOCUMENT_FONT_SIZE);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn corrupt_settings_json_is_backed_up_and_reported() {
        let dir = std::env::temp_dir().join(format!(
            "daynote-settings-corrupt-{}",
            uuid::Uuid::new_v4().simple()
        ));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        fs::write(&path, "{ invalid json").unwrap();

        let (loaded, notice) = load_persisted_settings(&path);
        assert!(loaded.notes_dir.is_none());
        let backup_name = notice.expect("should report corrupt backup file");
        assert!(backup_name.starts_with("settings.json.corrupt-"));
        assert!(dir.join(&backup_name).is_file());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn dock_hide_mode_defaults_to_strip_and_serializes_lowercase() {
        assert_eq!(DockHideMode::default(), DockHideMode::Strip);
        assert_eq!(
            serde_json::to_value(DockHideMode::Strip).unwrap(),
            serde_json::json!("strip")
        );
        assert_eq!(
            serde_json::to_value(DockHideMode::Tag).unwrap(),
            serde_json::json!("tag")
        );
        assert_eq!(
            serde_json::from_str::<DockHideMode>(r#""strip""#).unwrap(),
            DockHideMode::Strip
        );
        assert_eq!(
            serde_json::from_str::<DockHideMode>(r#""tag""#).unwrap(),
            DockHideMode::Tag
        );
    }

    #[test]
    fn legacy_settings_json_clamps_old_peek_width_and_defaults_new_fields() {
        let legacy_json = r#"{"dockPeekWidth": 20}"#;
        let loaded: PersistedSettings = serde_json::from_str(legacy_json).unwrap();
        assert_eq!(
            loaded.dock_peek_width.map(clamp_dock_peek_width),
            Some(MAX_DOCK_PEEK_WIDTH)
        );
        assert_eq!(loaded.dock_hide_mode, None);
        assert_eq!(loaded.dock_strip_width, None);
        assert_eq!(loaded.dock_handle_length, None);
        assert_eq!(loaded.default_note_color, None);
        assert_eq!(loaded.new_note_mode, None);
        assert!(!loaded.autostart_initialized);
        assert_eq!(loaded.document_content_width, None);
        assert_eq!(loaded.note_font_size, None);
        assert_eq!(loaded.document_font_size, None);
        assert_eq!(loaded.auto_check_updates, None);
        assert_eq!(loaded.auto_download_updates, None);
        assert_eq!(loaded.notified_update_version, None);
        assert_eq!(loaded.skipped_update_version, None);
        assert_eq!(NewNoteMode::default(), NewNoteMode::Window);
    }

    #[test]
    fn autostart_initialized_defaults_false_for_legacy_and_persists_true() {
        let legacy: PersistedSettings = serde_json::from_str("{}").unwrap();
        assert!(!legacy.autostart_initialized);

        let initialized: PersistedSettings =
            serde_json::from_str(r#"{"autostartInitialized": true}"#).unwrap();
        assert!(initialized.autostart_initialized);
        let serialized = serde_json::to_value(&initialized).unwrap();
        assert_eq!(serialized["autostartInitialized"], true);
    }

    #[test]
    fn legacy_settings_json_populates_default_cheat_sheet_shortcut() {
        let legacy_json = r#"{
            "shortcuts": {
                "newNote": "CommandOrControl+Alt+N",
                "showAll": "CommandOrControl+Alt+S",
                "hideAll": null
            }
        }"#;
        let loaded: PersistedSettings = serde_json::from_str(legacy_json).unwrap();
        assert_eq!(
            loaded.shortcuts.cheat_sheet.as_deref(),
            Some("CommandOrControl+Alt+Slash")
        );

        let cleared_json = r#"{
            "shortcuts": {
                "newNote": "CommandOrControl+Alt+N",
                "showAll": null,
                "hideAll": null,
                "cheatSheet": null
            }
        }"#;
        let cleared: PersistedSettings = serde_json::from_str(cleared_json).unwrap();
        assert_eq!(cleared.shortcuts.cheat_sheet, None);
    }

    #[test]
    fn onboarding_flags_only_trigger_on_fresh_install_without_account_history() {
        // Fresh install, never logged in
        assert_eq!(resolve_onboarding_flags(false, false, None, None), (false, false));

        // Existing user upgrading (settings.json already existed, fields absent)
        assert_eq!(resolve_onboarding_flags(true, false, None, None), (true, true));

        // Fresh settings.json but account history exists
        assert_eq!(resolve_onboarding_flags(false, true, None, None), (true, true));

        // Explicit persisted values respected when not logged in
        assert_eq!(
            resolve_onboarding_flags(true, false, Some(true), Some(false)),
            (true, false)
        );
        assert_eq!(
            resolve_onboarding_flags(true, false, Some(true), Some(true)),
            (true, true)
        );
    }
}
