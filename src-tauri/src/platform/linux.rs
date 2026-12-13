use tauri::WebviewWindow;

pub fn apply_sticky_window_style(window: &WebviewWindow) {
    let _ = window.set_skip_taskbar(true);
}
