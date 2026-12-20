use std::path::PathBuf;
use std::sync::Mutex;

use daynote_core::{
    CreateNoteInput, DirectorySwitchMode, DockEdge, Note, NoteColor, NotePatch, NoteStore,
};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_dialog::DialogExt;

use crate::cheatsheet::{self, CheatSheetTarget, InsertMarkdownPayload};
use crate::dock::{
    compute_new_note_position, dockable_edges_for, logical_rect_from_physical, note_logical_rect,
    read_all_monitor_work_areas, read_window_and_work_area, DockManager, DockStatePayload,
    LogicalRect, RectPx,
};
use crate::platform;
use crate::settings::{
    self, NewNoteMode, SettingsManager, SettingsSnapshot, ShortcutAction, ShortcutCheckResult,
    ShortcutConfig, SETTINGS_CHANGED_EVENT,
};
use crate::tray;
use crate::updater::{self, UpdateStatusPayload, UpdaterManager};
use crate::watcher::{self, NotesWatcher};
use crate::windows::{
    close_all_note_windows, close_note_window, open_note_window, reveal_window_once,
    window_label_for_note,
};

pub struct AppState {
    pub store: Mutex<NoteStore>,
}

fn resolve_creation_work_area(
    app: &AppHandle,
    anchor_note_id: Option<&str>,
) -> (LogicalRect, Vec<DockEdge>) {
    let all_physical = read_all_monitor_work_areas(app);
    let mut physical: Option<(RectPx, f64)> = None;
    if let Some(anchor_id) = anchor_note_id {
        let label = window_label_for_note(anchor_id);
        if let Some(window) = app.get_webview_window(&label) {
            if let Some((_win_rect, work_rect, scale)) = read_window_and_work_area(&window) {
                physical = Some((work_rect, scale));
            }
        }
    }
    if physical.is_none() {
        let monitor = app.primary_monitor().ok().flatten().or_else(|| {
            app.available_monitors().ok().and_then(|mut monitors| {
                if monitors.is_empty() {
                    None
                } else {
                    Some(monitors.remove(0))
                }
            })
        });
        if let Some(monitor) = monitor {
            let work_area = monitor.work_area();
            physical = Some((
                RectPx {
                    x: work_area.position.x,
                    y: work_area.position.y,
                    width: work_area.size.width as i32,
                    height: work_area.size.height as i32,
                },
                monitor.scale_factor(),
            ));
        }
    }
    let (work_phys, scale) = physical.unwrap_or((
        RectPx {
            x: 0,
            y: 0,
            width: 1920,
            height: 1040,
        },
        1.0,
    ));
    let work_logical = logical_rect_from_physical(work_phys, scale);
    let dockable = if all_physical.is_empty() {
        vec![DockEdge::Left, DockEdge::Right, DockEdge::Top]
    } else {
        dockable_edges_for(work_phys, &all_physical)
    };
    (work_logical, dockable)
}

pub fn create_note_and_open(
    app: &AppHandle,
    input: Option<CreateNoteInput>,
) -> Result<Note, String> {
    create_note_and_open_with_options(app, input, true)
}

pub fn create_note_and_open_with_options(
    app: &AppHandle,
    input: Option<CreateNoteInput>,
    auto_focus_title: bool,
) -> Result<Note, String> {
    let state = app.state::<AppState>();
    let mut adjusted = input.unwrap_or_default();
    if adjusted.color.is_none() {
        if let Some(manager) = app.try_state::<SettingsManager>() {
            adjusted.color = Some(manager.default_note_color());
        }
    }
    let existing_notes = {
        let store = state.store.lock().map_err(|e| e.to_string())?;
        store.list_notes().map_err(|e| e.to_string())?
    };

    if adjusted.x.is_none() || adjusted.y.is_none() {
        let width = adjusted.width.unwrap_or(320.0).max(240.0);
        let height = adjusted.height.unwrap_or(360.0).max(180.0);
        let anchor_rect = adjusted.anchor_note_id.as_deref().and_then(|anchor_id| {
            existing_notes
                .iter()
                .find(|note| note.meta.id == anchor_id)
                .map(note_logical_rect)
        });
        let existing_rects: Vec<LogicalRect> =
            existing_notes.iter().map(note_logical_rect).collect();
        let (work_area, dockable_edges) =
            resolve_creation_work_area(app, adjusted.anchor_note_id.as_deref());
        let (computed_x, computed_y) = compute_new_note_position(
            width,
            height,
            anchor_rect,
            &existing_rects,
            work_area,
            &dockable_edges,
        );
        if adjusted.x.is_none() {
            adjusted.x = Some(computed_x);
        }
        if adjusted.y.is_none() {
            adjusted.y = Some(computed_y);
        }
    }

    let note = {
        let store = state.store.lock().map_err(|e| e.to_string())?;
        store
            .create_note(Some(adjusted))
            .map_err(|e| e.to_string())?
    };
    watcher::mark_internal_write(app);
    open_note_window(app, &note, auto_focus_title)?;
    tray::emit_tray_refresh(app);
    Ok(note)
}

#[tauri::command]
pub async fn list_notes(state: State<'_, AppState>) -> Result<Vec<Note>, String> {
    let store = state.store.lock().map_err(|e| e.to_string())?;
    store.list_notes().map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn get_note(state: State<'_, AppState>, id: String) -> Result<Note, String> {
    let store = state.store.lock().map_err(|e| e.to_string())?;
    store.get_note(&id).map_err(|e| e.to_string())
}

/// Must be `async fn` so Tauri runs it off the Win32 main UI thread, preventing the
/// classic WebView2 `wry#583` deadlock when calling `WebviewWindowBuilder::build()`.
#[tauri::command]
pub async fn create_note(app: AppHandle, input: Option<CreateNoteInput>) -> Result<Note, String> {
    let app_handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || create_note_and_open(&app_handle, input))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn reveal_note_window(app: AppHandle, id: String) -> Result<(), String> {
    reveal_window_once(&app, &id, false);
    Ok(())
}

#[tauri::command]
pub async fn rename_note(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    title: String,
) -> Result<Note, String> {
    let trimmed = title.trim();
    if trimmed.is_empty() {
        return Err("便签名称不能为空".to_string());
    }
    let note = {
        let store = state.store.lock().map_err(|e| e.to_string())?;
        store
            .rename_note(&id, trimmed)
            .map_err(|e| e.to_string())?
    };
    watcher::mark_internal_write(&app);
    tray::emit_tray_refresh(&app);
    cheatsheet::notify_target_title_updated(&app, &id);
    Ok(note)
}

#[tauri::command]
pub async fn patch_note(
    app: AppHandle,
    state: State<'_, AppState>,
    dock: State<'_, DockManager>,
    id: String,
    patch: NotePatch,
) -> Result<Note, String> {
    let pinned_changed = patch.pinned;
    let collapsed_changed = patch.collapsed;
    let visible_changed = patch.visible;
    let note = {
        let store = state.store.lock().map_err(|e| e.to_string())?;
        store.patch_note(&id, patch).map_err(|e| e.to_string())?
    };
    watcher::mark_internal_write(&app);

    if pinned_changed.is_some() || collapsed_changed.is_some() {
        dock.update_flags(&app, &id, pinned_changed, collapsed_changed);
    }
    if visible_changed == Some(false) {
        dock.unregister_window_and_rebalance(&app, &id);
        close_note_window(&app, &id);
        tray::emit_tray_refresh(&app);
    } else if visible_changed == Some(true) {
        let _ = open_note_window(&app, &note, false);
        tray::emit_tray_refresh(&app);
    }
    Ok(note)
}

#[tauri::command]
pub async fn hide_note(
    app: AppHandle,
    state: State<'_, AppState>,
    dock: State<'_, DockManager>,
    id: String,
) -> Result<(), String> {
    {
        let store = state.store.lock().map_err(|e| e.to_string())?;
        store
            .patch_note(
                &id,
                NotePatch {
                    visible: Some(false),
                    ..Default::default()
                },
            )
            .map_err(|e| e.to_string())?;
    }
    watcher::mark_internal_write(&app);
    dock.unregister_window_and_rebalance(&app, &id);
    close_note_window(&app, &id);
    tray::emit_tray_refresh(&app);
    Ok(())
}

#[tauri::command]
pub async fn delete_note(
    app: AppHandle,
    state: State<'_, AppState>,
    dock: State<'_, DockManager>,
    id: String,
) -> Result<(), String> {
    {
        let store = state.store.lock().map_err(|e| e.to_string())?;
        store.delete_note(&id).map_err(|e| e.to_string())?;
    }
    watcher::mark_internal_write(&app);
    dock.unregister_window_and_rebalance(&app, &id);
    close_note_window(&app, &id);
    tray::emit_tray_refresh(&app);
    Ok(())
}

#[tauri::command]
pub async fn get_notes_dir(state: State<'_, AppState>) -> Result<String, String> {
    let store = state.store.lock().map_err(|e| e.to_string())?;
    Ok(store.notes_dir().to_string_lossy().to_string())
}

#[tauri::command]
pub async fn set_note_dock(
    app: AppHandle,
    state: State<'_, AppState>,
    dock: State<'_, DockManager>,
    id: String,
    edge: Option<DockEdge>,
) -> Result<Note, String> {
    dock.set_dock_edge(&app, &id, edge)?;
    let note = {
        let store = state.store.lock().map_err(|e| e.to_string())?;
        store.get_note(&id).map_err(|e| e.to_string())?
    };
    tray::emit_tray_refresh(&app);
    Ok(note)
}

#[tauri::command]
pub async fn toggle_note_dock(
    app: AppHandle,
    state: State<'_, AppState>,
    dock: State<'_, DockManager>,
    id: String,
) -> Result<Note, String> {
    dock.toggle_dock(&app, &id)?;
    let note = {
        let store = state.store.lock().map_err(|e| e.to_string())?;
        store.get_note(&id).map_err(|e| e.to_string())?
    };
    tray::emit_tray_refresh(&app);
    Ok(note)
}

#[tauri::command]
pub async fn toggle_dock_auto_hide_pause(
    app: AppHandle,
    dock: State<'_, DockManager>,
    id: String,
) -> Result<DockStatePayload, String> {
    Ok(dock.toggle_auto_hide_paused(&app, &id))
}

#[tauri::command]
pub async fn hide_docked_note(
    app: AppHandle,
    dock: State<'_, DockManager>,
    id: String,
) -> Result<(), String> {
    dock.hide_docked_now(&app, &id);
    Ok(())
}

#[tauri::command]
pub async fn notify_note_activity(
    dock: State<'_, DockManager>,
    id: String,
    typing: bool,
    hold_open: Option<bool>,
) -> Result<(), String> {
    dock.notify_activity(&id, typing, hold_open);
    Ok(())
}

#[tauri::command]
pub async fn get_dock_state(
    dock: State<'_, DockManager>,
    id: String,
) -> Result<DockStatePayload, String> {
    Ok(dock.get_dock_state(&id))
}

#[tauri::command]
pub async fn open_external_url(url: String) -> Result<(), String> {
    platform::open_external_url(&url)
}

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
    Ok(manager.check_for_updates(&app, false).await)
}

#[tauri::command]
pub async fn install_available_update(
    app: AppHandle,
    manager: State<'_, UpdaterManager>,
) -> Result<(), String> {
    manager.install_available_update(&app).await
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
pub async fn get_settings(
    app: AppHandle,
    manager: State<'_, SettingsManager>,
) -> Result<SettingsSnapshot, String> {
    Ok(manager.snapshot(&app))
}

#[tauri::command]
pub async fn pick_notes_directory(app: AppHandle) -> Result<Option<String>, String> {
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
        return Err(
            "当前受环境变量 DAYNOTE_DIR 覆盖，请取消环境变量后再切换存储目录".to_string(),
        );
    }

    let new_store = {
        let state = app.state::<AppState>();
        let store = state.store.lock().map_err(|e| e.to_string())?;
        store
            .migrate_to_dir(target, mode)
            .map_err(|e| e.to_string())?
    };
    let new_dir = new_store.notes_dir().to_path_buf();

    close_all_note_windows(app);
    {
        let state = app.state::<AppState>();
        let mut store = state.store.lock().map_err(|e| e.to_string())?;
        *store = new_store;
    }

    let persisted_setting = setting_value.map(|_| new_dir.to_string_lossy().to_string());
    manager.set_notes_dir_setting(persisted_setting)?;

    if let Some(watcher) = app.try_state::<NotesWatcher>() {
        watcher.rewatch(new_dir);
        watcher.mark_internal_write();
    }

    let notes = {
        let state = app.state::<AppState>();
        let store = state.store.lock().map_err(|e| e.to_string())?;
        store.ensure_welcome_note().map_err(|e| e.to_string())?
    };
    for note in notes {
        if note.meta.visible {
            let _ = open_note_window(app, &note, false);
        }
    }
    watcher::mark_internal_write(app);

    let snapshot = manager.snapshot(app);
    let _ = app.emit(SETTINGS_CHANGED_EVENT, &snapshot);
    tray::emit_tray_refresh(app);
    Ok(snapshot)
}

#[tauri::command]
pub async fn change_notes_directory(
    app: AppHandle,
    target_dir: String,
    mode: DirectorySwitchMode,
) -> Result<SettingsSnapshot, String> {
    let trimmed = target_dir.trim().to_string();
    if trimmed.is_empty() {
        return Err("目标目录不能为空".to_string());
    }
    let app_handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        switch_notes_directory(
            &app_handle,
            PathBuf::from(&trimmed),
            Some(trimmed),
            mode,
        )
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn reset_notes_directory(
    app: AppHandle,
    mode: DirectorySwitchMode,
) -> Result<SettingsSnapshot, String> {
    let app_handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let default_dir = app_handle
            .state::<SettingsManager>()
            .default_notes_dir()
            .to_path_buf();
        switch_notes_directory(&app_handle, default_dir, None, mode)
    })
    .await
    .map_err(|e| e.to_string())?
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
pub async fn set_autostart_enabled(
    app: AppHandle,
    manager: State<'_, SettingsManager>,
    enabled: bool,
) -> Result<SettingsSnapshot, String> {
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
    manager: State<'_, SettingsManager>,
    shortcuts: ShortcutConfig,
) -> Result<SettingsSnapshot, String> {
    manager.update_shortcuts(&app, shortcuts)
}

#[tauri::command]
pub async fn update_dock_peek_width(
    app: AppHandle,
    manager: State<'_, SettingsManager>,
    width: u32,
) -> Result<SettingsSnapshot, String> {
    manager.update_dock_peek_width(&app, width)
}

#[tauri::command]
pub async fn update_dock_handle_length(
    app: AppHandle,
    manager: State<'_, SettingsManager>,
    length: u32,
) -> Result<SettingsSnapshot, String> {
    manager.update_dock_handle_length(&app, length)
}

#[tauri::command]
pub async fn update_default_note_color(
    app: AppHandle,
    manager: State<'_, SettingsManager>,
    color: NoteColor,
) -> Result<SettingsSnapshot, String> {
    manager.update_default_note_color(&app, color)
}

#[tauri::command]
pub async fn update_new_note_mode(
    app: AppHandle,
    manager: State<'_, SettingsManager>,
    mode: NewNoteMode,
) -> Result<SettingsSnapshot, String> {
    manager.update_new_note_mode(&app, mode)
}

#[tauri::command]
pub async fn open_settings_window(app: AppHandle) -> Result<(), String> {
    tray::hide_tray_menu(&app);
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
pub async fn open_cheatsheet_window(app: AppHandle) -> Result<(), String> {
    let app_handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        cheatsheet::open_cheatsheet_window_blocking(&app_handle)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn close_cheatsheet_window(app: AppHandle) -> Result<(), String> {
    cheatsheet::close_cheatsheet_window(&app);
    Ok(())
}

#[tauri::command]
pub async fn get_cheatsheet_target(app: AppHandle) -> Result<Option<CheatSheetTarget>, String> {
    let app_handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || cheatsheet::get_cheatsheet_target(&app_handle))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn insert_markdown_into_last_note(
    app: AppHandle,
    payload: InsertMarkdownPayload,
) -> Result<CheatSheetTarget, String> {
    let app_handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        cheatsheet::insert_markdown_into_last_note_blocking(&app_handle, payload)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn tray_open_cheatsheet(app: AppHandle) -> Result<(), String> {
    tray::hide_tray_menu(&app);
    let app_handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        cheatsheet::open_cheatsheet_window_blocking(&app_handle)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn get_tray_snapshot(app: AppHandle) -> Result<tray::TraySnapshot, String> {
    Ok(tray::build_tray_snapshot(&app))
}

#[tauri::command]
pub async fn tray_create_note(app: AppHandle) -> Result<(), String> {
    tray::hide_tray_menu(&app);
    let app_handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || create_note_and_open(&app_handle, None))
        .await
        .map_err(|e| e.to_string())??;
    Ok(())
}

#[tauri::command]
pub async fn tray_show_all_notes(app: AppHandle) -> Result<(), String> {
    tray::hide_tray_menu(&app);
    let app_handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || tray::show_all_notes_blocking(&app_handle))
        .await
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub async fn tray_hide_all_notes(app: AppHandle) -> Result<(), String> {
    tray::hide_tray_menu(&app);
    let app_handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || tray::hide_all_notes_blocking(&app_handle))
        .await
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub async fn tray_restore_note(app: AppHandle, id: String) -> Result<(), String> {
    tray::hide_tray_menu(&app);
    let app_handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || tray::restore_note_blocking(&app_handle, &id))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn tray_check_updates(app: AppHandle) -> Result<(), String> {
    tray::hide_tray_menu(&app);
    let app_handle = app.clone();
    tauri::async_runtime::spawn(async move {
        let window_app = app_handle.clone();
        let _ = tauri::async_runtime::spawn_blocking(move || {
            updater::open_updater_window(&window_app)
        })
        .await;
        let manager = app_handle.state::<UpdaterManager>();
        let _ = manager.check_for_updates(&app_handle, false).await;
    });
    Ok(())
}

#[tauri::command]
pub async fn tray_quit_app(app: AppHandle) -> Result<(), String> {
    tray::hide_tray_menu(&app);
    app.exit(0);
    Ok(())
}

#[tauri::command]
pub async fn hide_tray_menu(app: AppHandle) -> Result<(), String> {
    tray::hide_tray_menu(&app);
    Ok(())
}

#[tauri::command]
pub async fn tray_show_preview(
    app: AppHandle,
    note_id: String,
    anchor_offset_y: f64,
) -> Result<(), String> {
    let app_handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        tray::show_tray_preview_blocking(&app_handle, &note_id, anchor_offset_y)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn tray_hide_preview(app: AppHandle) -> Result<(), String> {
    tray::hide_tray_preview(&app);
    Ok(())
}

#[tauri::command]
pub async fn tray_focus_note(app: AppHandle, note_id: String) -> Result<(), String> {
    tray::hide_tray_menu(&app);
    let app_handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || tray::focus_note_blocking(&app_handle, &note_id))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn tray_hide_note(app: AppHandle, note_id: String) -> Result<(), String> {
    let app_handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        tray::hide_note_from_tray_blocking(&app_handle, &note_id)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveImageResult {
    pub rel_path: String,
    pub file_name: String,
}

#[tauri::command]
pub async fn open_or_create_note_by_title(
    app: AppHandle,
    title: String,
    anchor_note_id: Option<String>,
) -> Result<Note, String> {
    let app_handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let trimmed = title.trim().to_string();
        if trimmed.is_empty() {
            return Err("双链目标名称不能为空".to_string());
        }
        let existing = {
            let state = app_handle.state::<AppState>();
            let store = state.store.lock().map_err(|e| e.to_string())?;
            store
                .find_note_by_title(&trimmed)
                .map_err(|e| e.to_string())?
        };

        if let Some(mut note) = existing {
            if !note.meta.visible {
                let state = app_handle.state::<AppState>();
                let store = state.store.lock().map_err(|e| e.to_string())?;
                note = store
                    .patch_note(
                        &note.meta.id,
                        NotePatch {
                            visible: Some(true),
                            ..Default::default()
                        },
                    )
                    .map_err(|e| e.to_string())?;
                watcher::mark_internal_write(&app_handle);
            }
            open_note_window(&app_handle, &note, false)?;
            reveal_window_once(&app_handle, &note.meta.id, true);
            if note.meta.dock_edge.is_some() {
                let dock = app_handle.state::<DockManager>();
                dock.expand_note_if_hidden(&app_handle, &note.meta.id);
            }
            tray::emit_tray_refresh(&app_handle);
            return Ok(note);
        }

        create_note_and_open_with_options(
            &app_handle,
            Some(CreateNoteInput {
                title: Some(trimmed),
                anchor_note_id,
                ..Default::default()
            }),
            false,
        )
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn save_pasted_image(
    state: State<'_, AppState>,
    mime_type: String,
    bytes: Vec<u8>,
) -> Result<SaveImageResult, String> {
    let store = state.store.lock().map_err(|e| e.to_string())?;
    let (rel_path, file_name) = store
        .save_image_asset(&mime_type, &bytes)
        .map_err(|e| e.to_string())?;
    Ok(SaveImageResult {
        rel_path,
        file_name,
    })
}

#[tauri::command]
pub async fn read_note_image(
    state: State<'_, AppState>,
    rel_path: String,
) -> Result<String, String> {
    let store = state.store.lock().map_err(|e| e.to_string())?;
    let (mime, bytes) = store
        .read_image_asset(&rel_path)
        .map_err(|e| e.to_string())?;
    Ok(format!("data:{mime};base64,{}", encode_base64(&bytes)))
}

fn encode_base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(((input.len() + 2) / 3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((triple >> 6) & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(triple & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}
