use tauri::WebviewWindow;

#[cfg(target_os = "windows")]
mod windows;

#[cfg(target_os = "macos")]
mod macos;

#[cfg(target_os = "linux")]
mod linux;

/// Applies platform-specific window styling/behavior (e.g. Windows taskbar skip / DWM corners,
/// macOS window level & collection behavior). Isolated here so macOS/Linux porting stays clean.
pub fn apply_sticky_window_style(window: &WebviewWindow) {
    #[cfg(target_os = "windows")]
    windows::apply_sticky_window_style(window);

    #[cfg(target_os = "macos")]
    macos::apply_sticky_window_style(window);

    #[cfg(target_os = "linux")]
    linux::apply_sticky_window_style(window);
}
