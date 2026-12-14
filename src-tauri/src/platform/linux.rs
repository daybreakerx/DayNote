use std::process::Command;
use tauri::WebviewWindow;

pub fn apply_sticky_window_style(window: &WebviewWindow) {
    let _ = window.set_skip_taskbar(true);
}

pub fn is_primary_mouse_down() -> bool {
    false
}

pub fn open_external_url(url: &str) -> Result<(), String> {
    Command::new("xdg-open")
        .arg(url)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}
