mod shortcuts;
mod storage;
#[cfg(test)]
mod tests;
mod types;
mod window;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use daynote_core::NoteColor;
use tauri::{AppHandle, Emitter, Manager};
#[cfg(not(any(target_os = "android", target_os = "ios")))]
use tauri_plugin_autostart::ManagerExt;
use tauri_plugin_global_shortcut::Shortcut;

use crate::i18n::AppLanguage;
use crate::runtime_env::atomic_write_text;

use storage::{
    has_existing_cloud_account_history, load_persisted_settings, resolve_profile_paths,
};
use types::{PersistedSettings, ShortcutConflictState};

pub(crate) use storage::resolve_onboarding_flags;
#[allow(unused_imports)]
pub use storage::{
    has_duplicate_shortcuts, normalize_shortcut_config, resolve_notes_dir,
    resolve_webview_data_dir,
};
#[allow(unused_imports)]
pub use types::{
    clamp_dock_handle_length, clamp_dock_peek_width, clamp_dock_strip_width,
    clamp_document_content_width, clamp_document_font_size, clamp_note_font_size, AutostartMode,
    DockHideMode, NewNoteMode, SettingsSnapshot, ShortcutAction, ShortcutCheckResult,
    ShortcutConfig, ShortcutRegistrationStatus, DEFAULT_DOCK_HANDLE_LENGTH,
    DEFAULT_DOCK_PEEK_WIDTH, DEFAULT_DOCK_STRIP_WIDTH, DEFAULT_DOCUMENT_CONTENT_WIDTH,
    DEFAULT_DOCUMENT_FONT_SIZE, DEFAULT_NOTE_FONT_SIZE, MAX_DOCK_HANDLE_LENGTH,
    MAX_DOCK_PEEK_WIDTH, MAX_DOCK_STRIP_WIDTH, MAX_DOCUMENT_CONTENT_WIDTH,
    MAX_DOCUMENT_FONT_SIZE, MAX_NOTE_FONT_SIZE, MIN_DOCK_HANDLE_LENGTH, MIN_DOCK_PEEK_WIDTH,
    MIN_DOCK_STRIP_WIDTH, MIN_DOCUMENT_CONTENT_WIDTH, MIN_DOCUMENT_FONT_SIZE, MIN_NOTE_FONT_SIZE,
    SETTINGS_CHANGED_EVENT, SETTINGS_WINDOW_LABEL,
};
pub use window::{
    close_settings_window, open_settings_window, open_settings_window_at,
    open_settings_window_onboarding,
};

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

    pub fn receive_beta_updates(&self) -> bool {
        self.config
            .lock()
            .ok()
            .and_then(|guard| guard.receive_beta_updates)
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

    pub fn set_receive_beta_updates(
        &self,
        app: &AppHandle,
        enabled: bool,
    ) -> Result<SettingsSnapshot, String> {
        self.mutate_config(|next| {
            next.receive_beta_updates = Some(enabled);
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
            receive_beta_updates: config.receive_beta_updates.unwrap_or(false),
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
