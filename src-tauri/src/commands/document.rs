use std::path::PathBuf;

use tauri::{AppHandle, WebviewWindow};

#[tauri::command]
pub async fn get_document_state(
    app: AppHandle,
    window_label: String,
) -> Result<crate::document::DocumentSnapshot, String> {
    crate::document::get_document_state(&app, &window_label)
}

#[tauri::command]
pub async fn save_document_file(
    app: AppHandle,
    window_label: String,
    content: String,
) -> Result<crate::document::DocumentSaveResult, String> {
    crate::document::save_document_file(&app, &window_label, content)
}

#[tauri::command]
pub async fn reload_document_file(
    app: AppHandle,
    window_label: String,
) -> Result<crate::document::DocumentSnapshot, String> {
    crate::document::reload_document_file(&app, &window_label)
}

#[tauri::command]
pub async fn read_document_image(
    app: AppHandle,
    window_label: String,
    raw_src: String,
) -> Result<String, String> {
    let app_handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        crate::document::read_document_image(&app_handle, &window_label, raw_src)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn save_document_pasted_image(
    app: AppHandle,
    window_label: String,
    mime_type: String,
    bytes: Vec<u8>,
) -> Result<crate::document::DocumentSaveImageResult, String> {
    let app_handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        crate::document::save_document_pasted_image(&app_handle, &window_label, &mime_type, &bytes)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn open_document_file(app: AppHandle, path: String) -> Result<String, String> {
    let app_handle = app.clone();
    let target = PathBuf::from(path.trim());
    tauri::async_runtime::spawn_blocking(move || {
        crate::document::open_document_window(
            &app_handle,
            target,
            crate::telemetry::DocumentOpenSource::Picker,
        )
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn reveal_document_in_folder(
    app: AppHandle,
    window_label: String,
) -> Result<(), String> {
    crate::document::reveal_document_in_folder(&app, &window_label)
}

#[tauri::command]
pub async fn reveal_document_window(app: AppHandle, window: WebviewWindow) -> Result<(), String> {
    crate::document::reveal_document_window(&app, &window)
}

#[tauri::command]
pub async fn force_close_document_window(
    app: AppHandle,
    window: WebviewWindow,
) -> Result<(), String> {
    crate::document::force_close_document_window(&app, &window)
}
