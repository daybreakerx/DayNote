use tauri::WebviewWindow;

pub fn apply_sticky_window_style(window: &WebviewWindow) {
    // Keep sticky notes unobtrusive on the Windows taskbar; managed via system tray.
    let _ = window.set_skip_taskbar(true);
}
