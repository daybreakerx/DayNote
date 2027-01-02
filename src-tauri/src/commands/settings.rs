use std::path::PathBuf;

use daynote_core::{
    resolve_cleanup_asset_path, scan_unreferenced_assets as core_scan_unreferenced_assets,
    DirectorySwitchMode, NoteColor, UnreferencedAssetsScan, DEFAULT_ASSET_CLEANUP_GRACE_PERIOD,
};
use tauri::{AppHandle, Emitter, Manager, State, WebviewWindow};
use tauri_plugin_dialog::DialogExt;

use crate::platform;
use crate::settings::{
    self, DockHideMode, NewNoteMode, SettingsManager, SettingsSnapshot, ShortcutAction,
    ShortcutCheckResult, ShortcutConfig, SETTINGS_CHANGED_EVENT,
};
use crate::tray;
use crate::updater::{self, UpdateStatusPayload, UpdaterManager};
use crate::watcher::{self, NotesWatcher};
use crate::windows::restore_visible_windows;

use super::{
    ensure_privileged_window, ensure_recovery_window, is_privileged_window_label, AppState,
};

#[tauri::command]
pub async fn get_update_status(
    manager: State<'_, UpdaterManager>,
) -> Result<UpdateStatusPayload, String> {
    Ok(manager.get_status())
}

#[tauri::command]
pub async fn check_for_updates(
    app: AppHandle,
    manager: State<'_, UpdaterManager>,
) -> Result<UpdateStatusPayload, String> {
    Ok(manager
        .check_for_updates(&app, updater::CheckTrigger::Manual)
        .await)
}

#[tauri::command]
pub async fn download_available_update(
    app: AppHandle,
    manager: State<'_, UpdaterManager>,
) -> Result<(), String> {
    manager.download_available_update(&app).await
}

#[tauri::command]
pub async fn install_ready_update(
    app: AppHandle,
    manager: State<'_, UpdaterManager>,
) -> Result<(), String> {
    manager.install_ready_update(&app).await
}

#[tauri::command]
pub async fn install_available_update(
    app: AppHandle,
    manager: State<'_, UpdaterManager>,
) -> Result<(), String> {
    manager.install_available_update(&app).await
}

#[tauri::command]
pub async fn skip_update_version(
    app: AppHandle,
    window: WebviewWindow,
    manager: State<'_, SettingsManager>,
    version: Option<String>,
) -> Result<SettingsSnapshot, String> {
    if !is_privileged_window_label(window.label())
        && window.label() != updater::UPDATER_WINDOW_LABEL
    {
        return Err(crate::i18n::pick(
            "当前窗口无权修改更新偏好",
            "This window is not authorized to change update preferences",
        )
        .to_string());
    }
    manager.set_skipped_update_version(&app, version)
}

#[tauri::command]
pub async fn open_updater_window(app: AppHandle) -> Result<(), String> {
    let app_handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || updater::open_updater_window(&app_handle))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn close_updater_window(app: AppHandle) -> Result<(), String> {
    updater::close_updater_window(&app);
    Ok(())
}

#[tauri::command]
pub async fn open_store_page() -> Result<(), String> {
    crate::platform::open_microsoft_store_page()
}

#[tauri::command]
pub async fn open_store_review() -> Result<(), String> {
    crate::platform::open_microsoft_store_review()
}

#[tauri::command]
pub async fn get_settings(
    app: AppHandle,
    manager: State<'_, SettingsManager>,
) -> Result<SettingsSnapshot, String> {
    Ok(manager.snapshot(&app))
}

#[tauri::command]
pub async fn set_auto_check_updates(
    app: AppHandle,
    window: WebviewWindow,
    manager: State<'_, SettingsManager>,
    enabled: bool,
) -> Result<SettingsSnapshot, String> {
    ensure_privileged_window(&window)?;
    manager.set_auto_check_updates(&app, enabled)
}

#[tauri::command]
pub async fn set_auto_download_updates(
    app: AppHandle,
    window: WebviewWindow,
    manager: State<'_, SettingsManager>,
    enabled: bool,
) -> Result<SettingsSnapshot, String> {
    ensure_privileged_window(&window)?;
    manager.set_auto_download_updates(&app, enabled)
}

#[tauri::command]
pub async fn set_receive_beta_updates(
    app: AppHandle,
    window: WebviewWindow,
    manager: State<'_, SettingsManager>,
    enabled: bool,
) -> Result<SettingsSnapshot, String> {
    ensure_privileged_window(&window)?;
    manager.set_receive_beta_updates(&app, enabled)
}

#[tauri::command]
pub async fn pick_notes_directory(
    app: AppHandle,
    window: WebviewWindow,
) -> Result<Option<String>, String> {
    ensure_privileged_window(&window)?;
    let app_handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let picked = app_handle.dialog().file().blocking_pick_folder();
        match picked {
            None => Ok(None),
            Some(file_path) => {
                let path = file_path.into_path().map_err(|e| e.to_string())?;
                Ok(Some(path.to_string_lossy().to_string()))
            }
        }
    })
    .await
    .map_err(|e| e.to_string())?
}

fn switch_notes_directory(
    app: &AppHandle,
    target: PathBuf,
    setting_value: Option<String>,
    mode: DirectorySwitchMode,
) -> Result<SettingsSnapshot, String> {
    let manager = app.state::<SettingsManager>();
    if manager.env_override_dir().is_some() {
        if let Some(sync) = app.try_state::<crate::sync::SyncManager>() {
            sync.finish_directory_switch(app, false);
        }
        return Err(crate::i18n::pick(
            "当前受环境变量 DAYNOTE_DIR 覆盖，请取消环境变量后再切换存储目录",
            "The notes folder is currently overridden by the DAYNOTE_DIR environment variable. Unset it before switching folders.",
        )
        .to_string());
    }

    // Flush and fully close old windows BEFORE migrating files or swapping store so
    // no unsaved editor buffer is lost or written into the new directory's store.
    crate::windows::close_all_note_windows_and_wait(app, std::time::Duration::from_millis(1800));

    let new_store = {
        let state = app.state::<AppState>();
        let store = match state.store.lock() {
            Ok(s) => s,
            Err(e) => {
                if let Some(sync) = app.try_state::<crate::sync::SyncManager>() {
                    sync.finish_directory_switch(app, false);
                }
                return Err(e.to_string());
            }
        };
        match store.migrate_to_dir(target, mode) {
            Ok(s) => s,
            Err(e) => {
                if let Some(sync) = app.try_state::<crate::sync::SyncManager>() {
                    sync.finish_directory_switch(app, false);
                }
                let _ = restore_visible_windows(app);
                return Err(e.to_string());
            }
        }
    };
    let new_dir = new_store.notes_dir().to_path_buf();

    {
        let state = app.state::<AppState>();
        let mut store = match state.store.lock() {
            Ok(s) => s,
            Err(e) => {
                if let Some(sync) = app.try_state::<crate::sync::SyncManager>() {
                    sync.finish_directory_switch(app, false);
                }
                return Err(e.to_string());
            }
        };
        *store = new_store;
    }

    let persisted_setting = setting_value.map(|_| new_dir.to_string_lossy().to_string());
    if let Err(e) = manager.set_notes_dir_setting(persisted_setting) {
        if let Some(sync) = app.try_state::<crate::sync::SyncManager>() {
            sync.finish_directory_switch(app, true);
        }
        return Err(e);
    }

    if let Some(watcher) = app.try_state::<NotesWatcher>() {
        watcher.rewatch(new_dir);
        watcher.mark_internal_write();
    }

    {
        let state = app.state::<AppState>();
        let store = state.store.lock().map_err(|e| {
            if let Some(sync) = app.try_state::<crate::sync::SyncManager>() {
                sync.finish_directory_switch(app, true);
            }
            e.to_string()
        })?;
        if let Err(e) = store.ensure_welcome_note_with_locale(crate::i18n::is_en()) {
            if let Some(sync) = app.try_state::<crate::sync::SyncManager>() {
                sync.finish_directory_switch(app, true);
            }
            return Err(e.to_string());
        }
    }
    if let Err(e) = restore_visible_windows(app) {
        if let Some(sync) = app.try_state::<crate::sync::SyncManager>() {
            sync.finish_directory_switch(app, true);
        }
        return Err(e);
    }
    watcher::mark_internal_write(app);

    let snapshot = manager.snapshot(app);
    let _ = app.emit(SETTINGS_CHANGED_EVENT, &snapshot);
    tray::emit_tray_refresh(app);
    if let Some(sync) = app.try_state::<crate::sync::SyncManager>() {
        sync.finish_directory_switch(app, true);
    }
    Ok(snapshot)
}

#[tauri::command]
pub async fn change_notes_directory(
    app: AppHandle,
    window: WebviewWindow,
    target_dir: String,
    mode: DirectorySwitchMode,
) -> Result<SettingsSnapshot, String> {
    ensure_privileged_window(&window)?;
    let trimmed = target_dir.trim().to_string();
    if trimmed.is_empty() {
        return Err(
            crate::i18n::pick("目标目录不能为空", "Target folder cannot be empty").to_string(),
        );
    }
    if app.state::<SettingsManager>().env_override_dir().is_some() {
        return Err(crate::i18n::pick(
            "当前受环境变量 DAYNOTE_DIR 覆盖，请取消环境变量后再切换存储目录",
            "The notes folder is currently overridden by the DAYNOTE_DIR environment variable. Unset it before switching folders.",
        )
        .to_string());
    }
    let target_path = PathBuf::from(&trimmed);
    if let Some(sync) = app.try_state::<crate::sync::SyncManager>() {
        sync.prepare_directory_switch_async(&app, &target_path)
            .await?;
    }
    let app_handle = app.clone();
    match tauri::async_runtime::spawn_blocking(move || {
        switch_notes_directory(&app_handle, target_path, Some(trimmed), mode)
    })
    .await
    {
        Ok(res) => res,
        Err(e) => {
            if let Some(sync) = app.try_state::<crate::sync::SyncManager>() {
                sync.finish_directory_switch(&app, false);
            }
            Err(e.to_string())
        }
    }
}

#[tauri::command]
pub async fn reset_notes_directory(
    app: AppHandle,
    window: WebviewWindow,
    mode: DirectorySwitchMode,
) -> Result<SettingsSnapshot, String> {
    ensure_privileged_window(&window)?;
    if app.state::<SettingsManager>().env_override_dir().is_some() {
        return Err(crate::i18n::pick(
            "当前受环境变量 DAYNOTE_DIR 覆盖，请取消环境变量后再切换存储目录",
            "The notes folder is currently overridden by the DAYNOTE_DIR environment variable. Unset it before switching folders.",
        )
        .to_string());
    }
    let default_dir = app
        .state::<SettingsManager>()
        .default_notes_dir()
        .to_path_buf();
    if let Some(sync) = app.try_state::<crate::sync::SyncManager>() {
        sync.prepare_directory_switch_async(&app, &default_dir)
            .await?;
    }
    let app_handle = app.clone();
    match tauri::async_runtime::spawn_blocking(move || {
        switch_notes_directory(&app_handle, default_dir, None, mode)
    })
    .await
    {
        Ok(res) => res,
        Err(e) => {
            if let Some(sync) = app.try_state::<crate::sync::SyncManager>() {
                sync.finish_directory_switch(&app, false);
            }
            Err(e.to_string())
        }
    }
}

#[tauri::command]
pub async fn open_notes_directory(app: AppHandle) -> Result<(), String> {
    let path = {
        let state = app.state::<AppState>();
        let store = state.store.lock().map_err(|e| e.to_string())?;
        store.notes_dir().to_path_buf()
    };
    platform::open_path(&path)
}

#[tauri::command]
pub async fn get_unreadable_files(
    app: AppHandle,
) -> Result<Vec<daynote_core::UnreadableFile>, String> {
    let state = app.state::<AppState>();
    let store = state.store.lock().map_err(|e| e.to_string())?;
    Ok(store.unreadable_files())
}

#[tauri::command]
pub async fn set_autostart_enabled(
    app: AppHandle,
    window: WebviewWindow,
    manager: State<'_, SettingsManager>,
    enabled: bool,
) -> Result<SettingsSnapshot, String> {
    ensure_privileged_window(&window)?;
    manager.set_autostart_enabled(&app, enabled)?;
    let snapshot = manager.snapshot(&app);
    let _ = app.emit(SETTINGS_CHANGED_EVENT, &snapshot);
    Ok(snapshot)
}

#[tauri::command]
pub async fn open_system_startup_settings() -> Result<(), String> {
    platform::open_system_startup_settings()
}

#[tauri::command]
pub async fn get_markdown_file_assoc_status() -> Result<platform::MarkdownFileAssocStatus, String> {
    Ok(platform::get_markdown_file_assoc_status())
}

#[tauri::command]
pub async fn set_default_markdown_handler(
    window: WebviewWindow,
) -> Result<platform::SetDefaultMarkdownResult, String> {
    ensure_privileged_window(&window)?;
    platform::set_default_markdown_handler()
}

#[tauri::command]
pub async fn open_system_default_apps_settings() -> Result<(), String> {
    let _ = platform::register_markdown_file_association();
    platform::open_system_default_apps_settings()
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrashAssetsResult {
    pub deleted_count: usize,
    pub freed_bytes: u64,
    pub failed: Vec<String>,
}

#[tauri::command]
pub async fn scan_unreferenced_assets(app: AppHandle) -> Result<UnreferencedAssetsScan, String> {
    let notes_dir = {
        let state = app.state::<AppState>();
        let store = state.store.lock().map_err(|e| e.to_string())?;
        store.notes_dir().to_path_buf()
    };
    tauri::async_runtime::spawn_blocking(move || {
        core_scan_unreferenced_assets(&notes_dir, DEFAULT_ASSET_CLEANUP_GRACE_PERIOD)
            .map_err(|e| crate::i18n::format_core_error(&e))
    })
    .await
    .map_err(|e| e.to_string())?
}

fn filter_live_unreferenced_targets(
    notes_dir: &std::path::Path,
    rel_paths: Vec<String>,
) -> Result<Vec<String>, String> {
    let live_scan = core_scan_unreferenced_assets(notes_dir, std::time::Duration::ZERO)
        .map_err(|e| crate::i18n::format_core_error(&e))?;
    let live_unreferenced: std::collections::HashSet<String> = live_scan
        .items
        .into_iter()
        .map(|item| item.rel_path.trim().replace('\\', "/").to_ascii_lowercase())
        .collect();
    let mut seen = std::collections::HashSet::new();
    Ok(rel_paths
        .into_iter()
        .filter(|rel| {
            let normalized = rel
                .trim()
                .replace('\\', "/")
                .trim_start_matches("./")
                .to_ascii_lowercase();
            live_unreferenced.contains(&normalized) && seen.insert(normalized)
        })
        .collect())
}

#[tauri::command]
pub async fn trash_unreferenced_assets(
    app: AppHandle,
    window: WebviewWindow,
    rel_paths: Vec<String>,
) -> Result<TrashAssetsResult, String> {
    ensure_privileged_window(&window)?;
    let notes_dir = {
        let state = app.state::<AppState>();
        let store = state.store.lock().map_err(|e| e.to_string())?;
        store.notes_dir().to_path_buf()
    };
    let app_handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        // Re-scan live unreferenced assets right before trashing and only move the
        // intersection (user_selected ∩ live_unreferenced) so recently re-referenced images
        // are never deleted.
        let safe_targets = filter_live_unreferenced_targets(&notes_dir, rel_paths)?;
        let mut deleted_count = 0usize;
        let mut freed_bytes = 0u64;
        let mut failed = Vec::new();
        let mut removed_keys = std::collections::HashSet::new();

        for rel_path in safe_targets {
            let abs_path = match resolve_cleanup_asset_path(&notes_dir, &rel_path) {
                Ok(p) => p,
                Err(_) => {
                    failed.push(rel_path);
                    continue;
                }
            };
            let size = std::fs::metadata(&abs_path).map(|m| m.len()).unwrap_or(0);
            match trash::delete(&abs_path) {
                Ok(()) => {
                    deleted_count += 1;
                    freed_bytes = freed_bytes.saturating_add(size);
                    let normalized = rel_path.trim().replace('\\', "/");
                    removed_keys.insert(normalized.to_ascii_lowercase());
                }
                Err(_) => {
                    failed.push(rel_path);
                }
            }
        }

        if deleted_count > 0 {
            watcher::mark_internal_write(&app_handle);
            if let Ok(Some(mut sync_state)) = crate::sync::state::SyncStateFile::load(&notes_dir) {
                let before = sync_state.assets.len();
                sync_state
                    .assets
                    .retain(|key, _| !removed_keys.contains(&key.to_ascii_lowercase()));
                if sync_state.assets.len() != before {
                    let _ = sync_state.save(&notes_dir);
                }
            }
        }

        Ok(TrashAssetsResult {
            deleted_count,
            freed_bytes,
            failed,
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn reveal_asset_in_folder(
    state: State<'_, AppState>,
    rel_path: String,
) -> Result<(), String> {
    let notes_dir = {
        let store = state.store.lock().map_err(|e| e.to_string())?;
        store.notes_dir().to_path_buf()
    };
    let abs_path = resolve_cleanup_asset_path(&notes_dir, &rel_path)
        .map_err(|e| crate::i18n::format_core_error(&e))?;
    platform::reveal_file_in_folder(&abs_path)
}

#[tauri::command]
pub async fn check_shortcut_availability(
    app: AppHandle,
    manager: State<'_, SettingsManager>,
    action: ShortcutAction,
    shortcut: String,
) -> Result<ShortcutCheckResult, String> {
    Ok(manager.check_shortcut_availability(&app, action, &shortcut))
}

#[tauri::command]
pub async fn update_shortcuts(
    app: AppHandle,
    window: WebviewWindow,
    manager: State<'_, SettingsManager>,
    shortcuts: ShortcutConfig,
) -> Result<SettingsSnapshot, String> {
    ensure_privileged_window(&window)?;
    manager.update_shortcuts(&app, shortcuts)
}

#[tauri::command]
pub async fn update_dock_hide_mode(
    app: AppHandle,
    window: WebviewWindow,
    manager: State<'_, SettingsManager>,
    mode: DockHideMode,
) -> Result<SettingsSnapshot, String> {
    ensure_privileged_window(&window)?;
    manager.update_dock_hide_mode(&app, mode)
}

#[tauri::command]
pub async fn update_dock_strip_width(
    app: AppHandle,
    window: WebviewWindow,
    manager: State<'_, SettingsManager>,
    width: u32,
) -> Result<SettingsSnapshot, String> {
    ensure_privileged_window(&window)?;
    manager.update_dock_strip_width(&app, width)
}

#[tauri::command]
pub async fn update_dock_peek_width(
    app: AppHandle,
    window: WebviewWindow,
    manager: State<'_, SettingsManager>,
    width: u32,
) -> Result<SettingsSnapshot, String> {
    ensure_privileged_window(&window)?;
    manager.update_dock_peek_width(&app, width)
}

#[tauri::command]
pub async fn update_dock_handle_length(
    app: AppHandle,
    window: WebviewWindow,
    manager: State<'_, SettingsManager>,
    length: u32,
) -> Result<SettingsSnapshot, String> {
    ensure_privileged_window(&window)?;
    manager.update_dock_handle_length(&app, length)
}

#[tauri::command]
pub async fn update_default_note_color(
    app: AppHandle,
    window: WebviewWindow,
    manager: State<'_, SettingsManager>,
    color: NoteColor,
) -> Result<SettingsSnapshot, String> {
    ensure_privileged_window(&window)?;
    manager.update_default_note_color(&app, color)
}

#[tauri::command]
pub async fn update_new_note_mode(
    app: AppHandle,
    window: WebviewWindow,
    manager: State<'_, SettingsManager>,
    mode: NewNoteMode,
) -> Result<SettingsSnapshot, String> {
    ensure_privileged_window(&window)?;
    manager.update_new_note_mode(&app, mode)
}

#[tauri::command]
pub async fn update_document_content_width(
    app: AppHandle,
    window: WebviewWindow,
    manager: State<'_, SettingsManager>,
    width: u32,
) -> Result<SettingsSnapshot, String> {
    if !is_privileged_window_label(window.label()) && !window.label().starts_with("doc-") {
        return Err(crate::i18n::pick(
            "当前窗口无权修改文档排版宽度",
            "This window is not authorized to change document content width",
        )
        .to_string());
    }
    manager.update_document_content_width(&app, width)
}

#[tauri::command]
pub async fn update_note_font_size(
    app: AppHandle,
    window: WebviewWindow,
    manager: State<'_, SettingsManager>,
    size: u32,
) -> Result<SettingsSnapshot, String> {
    if !is_privileged_window_label(window.label()) && !window.label().starts_with("note-") {
        return Err(crate::i18n::pick(
            "当前窗口无权修改便签字体大小",
            "This window is not authorized to change note font size",
        )
        .to_string());
    }
    manager.update_note_font_size(&app, size)
}

#[tauri::command]
pub async fn update_document_font_size(
    app: AppHandle,
    window: WebviewWindow,
    manager: State<'_, SettingsManager>,
    size: u32,
) -> Result<SettingsSnapshot, String> {
    if !is_privileged_window_label(window.label()) && !window.label().starts_with("doc-") {
        return Err(crate::i18n::pick(
            "当前窗口无权修改文档字体大小",
            "This window is not authorized to change document font size",
        )
        .to_string());
    }
    manager.update_document_font_size(&app, size)
}

#[tauri::command]
pub async fn set_app_language(
    app: AppHandle,
    window: WebviewWindow,
    manager: State<'_, SettingsManager>,
    language: crate::i18n::AppLanguage,
) -> Result<SettingsSnapshot, String> {
    ensure_privileged_window(&window)?;
    manager.update_language(&app, language)
}

#[tauri::command]
pub async fn open_settings_window(app: AppHandle) -> Result<(), String> {
    tray::hide_tray_menu_and_wait(&app).await;
    let app_handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || settings::open_settings_window(&app_handle))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn close_settings_window(app: AppHandle) -> Result<(), String> {
    settings::close_settings_window(&app);
    Ok(())
}

#[tauri::command]
pub async fn open_settings_section(app: AppHandle, section: String) -> Result<(), String> {
    tray::hide_tray_menu_and_wait(&app).await;
    let app_handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        settings::open_settings_window_at(&app_handle, Some(section.as_str()))
    })
    .await
    .map_err(|e| e.to_string())??;
    Ok(())
}

#[tauri::command]
pub async fn dismiss_welcome_cloud_guide(
    app: AppHandle,
    settings: State<'_, SettingsManager>,
) -> Result<SettingsSnapshot, String> {
    settings.dismiss_welcome_cloud_guide(&app)
}

#[tauri::command]
pub async fn report_frontend_error(
    app: AppHandle,
    source: String,
    message: String,
    stack: Option<String>,
) -> Result<(), String> {
    let config_dir = app
        .try_state::<crate::recovery::RecoveryState>()
        .map(|s| s.config_dir().to_path_buf())
        .or_else(|| app.try_state::<SettingsManager>().map(|m| m.config_dir()))
        .unwrap_or_else(crate::recovery::resolve_early_config_dir);
    crate::recovery::append_frontend_crash_log(&config_dir, &source, &message, stack.as_deref())
}

#[tauri::command]
pub async fn get_recovery_state(
    state: State<'_, crate::recovery::RecoveryState>,
) -> Result<crate::recovery::RecoverySnapshot, String> {
    Ok(state.snapshot())
}

#[tauri::command]
pub async fn recovery_open_notes_dir(
    window: WebviewWindow,
    state: State<'_, crate::recovery::RecoveryState>,
) -> Result<(), String> {
    ensure_recovery_window(&window)?;
    let notes_dir = state.notes_dir();
    if !notes_dir.exists() {
        return Err(
            crate::i18n::pick("便签文件夹不存在", "Notes folder does not exist").to_string(),
        );
    }
    platform::open_path(notes_dir)
}

#[tauri::command]
pub async fn recovery_open_logs_dir(
    window: WebviewWindow,
    state: State<'_, crate::recovery::RecoveryState>,
) -> Result<(), String> {
    ensure_recovery_window(&window)?;
    let logs_dir = state.logs_dir();
    let _ = std::fs::create_dir_all(&logs_dir);
    platform::open_path(&logs_dir)
}

#[tauri::command]
pub async fn recovery_reset_layout(
    window: WebviewWindow,
    state: State<'_, crate::recovery::RecoveryState>,
) -> Result<Option<String>, String> {
    ensure_recovery_window(&window)?;
    crate::recovery::reset_layout(state.notes_dir())
}

#[tauri::command]
pub async fn recovery_reset_settings(
    window: WebviewWindow,
    state: State<'_, crate::recovery::RecoveryState>,
) -> Result<Option<String>, String> {
    ensure_recovery_window(&window)?;
    crate::recovery::reset_settings(state.config_dir())
}

#[tauri::command]
pub async fn recovery_relaunch_normal(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, crate::recovery::RecoveryState>,
) -> Result<(), String> {
    ensure_recovery_window(&window)?;
    crate::recovery::mark_clean_exit(state.config_dir(), state.current_version());

    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    if !cfg!(debug_assertions) {
        tauri_plugin_single_instance::destroy(&app);
    }

    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    std::process::Command::new(exe)
        .spawn()
        .map_err(|e| e.to_string())?;
    app.exit(0);
    Ok(())
}

#[tauri::command]
pub async fn recovery_quit_app(app: AppHandle, window: WebviewWindow) -> Result<(), String> {
    ensure_recovery_window(&window)?;
    app.exit(0);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filter_live_unreferenced_targets_excludes_newly_referenced_assets() {
        let dir = std::env::temp_dir().join(format!(
            "daynote-live-unreferenced-test-{}",
            uuid::Uuid::new_v4().simple()
        ));
        let assets = dir.join("assets");
        std::fs::create_dir_all(&assets).unwrap();
        std::fs::write(assets.join("still-orphan.png"), b"a").unwrap();
        std::fs::write(assets.join("relinked.png"), b"b").unwrap();
        // User re-referenced `relinked.png` between scan and trash click
        std::fs::write(dir.join("Note.md"), "![ok](assets/relinked.png)").unwrap();

        let safe = filter_live_unreferenced_targets(
            &dir,
            vec![
                "assets/still-orphan.png".to_string(),
                "assets/relinked.png".to_string(),
            ],
        )
        .unwrap();
        assert_eq!(safe, vec!["assets/still-orphan.png".to_string()]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
