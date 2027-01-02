use std::collections::HashMap;

use tauri::{AppHandle, Emitter};
#[cfg(not(any(target_os = "android", target_os = "ios")))]
use tauri_plugin_autostart::ManagerExt;
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut};

use super::storage::{has_duplicate_shortcuts, normalize_shortcut_config};
use super::types::{
    ShortcutAction, ShortcutCheckResult, ShortcutConfig, ShortcutConflictKind,
    ShortcutConflictState, SETTINGS_CHANGED_EVENT,
};
use super::{SettingsManager, SettingsSnapshot};

impl SettingsManager {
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
