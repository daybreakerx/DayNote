use std::sync::Mutex;

use daynote_core::{CreateNoteInput, Note, NotePatch, NoteStore};
use tauri::{AppHandle, Manager, State};

use crate::windows::{close_note_window, open_note_window, window_label_for_note};

pub struct AppState {
    pub store: Mutex<NoteStore>,
}

#[tauri::command]
pub fn list_notes(state: State<'_, AppState>) -> Result<Vec<Note>, String> {
    let store = state.store.lock().map_err(|e| e.to_string())?;
    store.list_notes().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn get_note(state: State<'_, AppState>, id: String) -> Result<Note, String> {
    let store = state.store.lock().map_err(|e| e.to_string())?;
    store.get_note(&id).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn create_note(
    app: AppHandle,
    state: State<'_, AppState>,
    input: Option<CreateNoteInput>,
) -> Result<Note, String> {
    let store = state.store.lock().map_err(|e| e.to_string())?;
    let note = store.create_note(input).map_err(|e| e.to_string())?;
    open_note_window(&app, &note)?;
    Ok(note)
}

#[tauri::command]
pub fn patch_note(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    patch: NotePatch,
) -> Result<Note, String> {
    let pinned_changed = patch.pinned;
    let store = state.store.lock().map_err(|e| e.to_string())?;
    let note = store.patch_note(&id, patch).map_err(|e| e.to_string())?;

    if let Some(pinned) = pinned_changed {
        let label = window_label_for_note(&id);
        if let Some(win) = app.get_webview_window(&label) {
            let _ = win.set_always_on_top(pinned);
        }
    }
    Ok(note)
}

#[tauri::command]
pub fn delete_note(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<(), String> {
    let store = state.store.lock().map_err(|e| e.to_string())?;
    store.delete_note(&id).map_err(|e| e.to_string())?;
    close_note_window(&app, &id);
    Ok(())
}

#[tauri::command]
pub fn get_notes_dir(state: State<'_, AppState>) -> Result<String, String> {
    let store = state.store.lock().map_err(|e| e.to_string())?;
    Ok(store.notes_dir().to_string_lossy().to_string())
}
