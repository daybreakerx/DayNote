use std::sync::Mutex;

use daynote_core::{CreateNoteInput, DockEdge, Note, NotePatch, NoteStore};
use tauri::{AppHandle, State};

use crate::dock::{DockManager, DockStatePayload};
use crate::platform;
use crate::updater::{self, UpdateStatusPayload, UpdaterManager};
use crate::windows::{close_note_window, open_note_window, reveal_window_once};

pub struct AppState {
    pub store: Mutex<NoteStore>,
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
pub async fn create_note(
    app: AppHandle,
    state: State<'_, AppState>,
    input: Option<CreateNoteInput>,
) -> Result<Note, String> {
    let note = {
        let store = state.store.lock().map_err(|e| e.to_string())?;
        store.create_note(input).map_err(|e| e.to_string())?
    };
    open_note_window(&app, &note)?;
    Ok(note)
}

#[tauri::command]
pub async fn reveal_note_window(app: AppHandle, id: String) -> Result<(), String> {
    reveal_window_once(&app, &id, false);
    Ok(())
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
    let note = {
        let store = state.store.lock().map_err(|e| e.to_string())?;
        store.patch_note(&id, patch).map_err(|e| e.to_string())?
    };

    if pinned_changed.is_some() || collapsed_changed.is_some() {
        dock.update_flags(&app, &id, pinned_changed, collapsed_changed);
    }
    Ok(note)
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
    dock.unregister_window(&id);
    close_note_window(&app, &id);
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
    let store = state.store.lock().map_err(|e| e.to_string())?;
    store.get_note(&id).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn toggle_note_dock(
    app: AppHandle,
    state: State<'_, AppState>,
    dock: State<'_, DockManager>,
    id: String,
) -> Result<Note, String> {
    dock.toggle_dock(&app, &id)?;
    let store = state.store.lock().map_err(|e| e.to_string())?;
    store.get_note(&id).map_err(|e| e.to_string())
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
