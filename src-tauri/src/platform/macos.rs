use std::path::Path;
use std::process::Command;
use tauri::WebviewWindow;

pub fn apply_sticky_window_style(_window: &WebviewWindow) {
    // Reserved for macOS NSVisualEffect / NSWindowCollectionBehavior tuning during macOS port.
}

pub fn set_window_clip_rect(_window: &WebviewWindow, _rect: Option<(i32, i32, i32, i32, i32)>) {}

pub fn show_window_no_activate(window: &WebviewWindow) {
    let _ = window.show();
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
