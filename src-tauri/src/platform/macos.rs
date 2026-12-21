use std::path::Path;
use std::process::Command;
use tauri::{AppHandle, WebviewWindow};

use super::DockHandleVisual;

pub fn uses_css_rounded_frame() -> bool {
    false
}

pub fn apply_rounded_window_corners(_window: &WebviewWindow) {}

pub fn apply_sticky_window_style(_window: &WebviewWindow) {
    // Reserved for macOS NSVisualEffect / NSWindowCollectionBehavior tuning during macOS port.
}

pub fn show_or_update_dock_handle(_app: &AppHandle, _key: &str, _visual: DockHandleVisual) {}

pub fn remove_dock_handle(_app: &AppHandle, _key: &str) {}

pub fn clear_all_dock_handles(_app: &AppHandle) {}

pub fn show_window_no_activate(window: &WebviewWindow) {
    let _ = window.show();
}

pub fn hide_window(window: &WebviewWindow) {
    let _ = window.hide();
}

pub fn is_primary_mouse_down() -> bool {
    false
}

pub fn open_external_url(url: &str) -> Result<(), String> {
    Command::new("open")
        .arg(url)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

pub fn open_path(path: &Path) -> Result<(), String> {
    Command::new("open")
        .arg(path)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

pub fn is_packaged_msix() -> bool {
    false
}

pub fn open_system_startup_settings() -> Result<(), String> {
    Ok(())
}

pub fn open_microsoft_store_page() -> Result<(), String> {
    Ok(())
}
