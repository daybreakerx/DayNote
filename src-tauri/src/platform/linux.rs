use std::path::Path;
use std::process::Command;
use tauri::{AppHandle, WebviewWindow};

use super::{
    DockHandleVisual, MarkdownFileAssocStatus, NativeTooltipVisual, SetDefaultMarkdownResult,
};

pub fn uses_css_rounded_frame() -> bool {
    false
}

pub fn apply_rounded_window_corners(_window: &WebviewWindow) {}

pub fn apply_tool_window_style(window: &WebviewWindow) {
    let _ = window.set_skip_taskbar(true);
}

pub fn apply_sticky_window_style(window: &WebviewWindow) {
    apply_tool_window_style(window);
}

pub fn show_or_update_dock_handle(_app: &AppHandle, _key: &str, _visual: DockHandleVisual) {}

pub fn remove_dock_handle(_app: &AppHandle, _key: &str) {}

pub fn clear_all_dock_handles(_app: &AppHandle) {}

pub fn show_native_tooltip(
    _app: &AppHandle,
    _visual: NativeTooltipVisual,
) -> Result<bool, String> {
    Ok(false)
}

pub fn hide_native_tooltip(_app: &AppHandle, _owner_label: &str, _tooltip_id: Option<&str>) {}

pub fn hide_native_tooltip_for_owner(_owner_label: &str) {}

pub fn destroy_native_tooltip() {}

pub fn set_window_no_activate(_window: &WebviewWindow, _no_activate: bool) {}

pub fn is_fullscreen_app_active() -> bool {
    false
}

pub fn ensure_window_topmost_no_activate(_window: &WebviewWindow) -> bool {
    false
}

pub fn ensure_dock_handle_topmost(_app: &AppHandle, _key: &str) {}

pub fn show_window_no_activate(window: &WebviewWindow) {
    let _ = window.set_skip_taskbar(true);
    let _ = window.show();
}

pub fn show_topmost_window_no_activate(window: &WebviewWindow) {
    let _ = window.set_skip_taskbar(true);
    let _ = window.set_always_on_top(true);
    let _ = window.show();
}

pub fn raise_window_topmost(window: &WebviewWindow) {
    let _ = window.set_always_on_top(true);
}

pub fn hide_window(window: &WebviewWindow) {
    let _ = window.hide();
}

pub fn is_primary_mouse_down() -> bool {
    false
}

pub fn is_shift_key_down() -> bool {
    false
}

pub fn show_fatal_error_dialog(title: &str, message: &str) {
    eprintln!("{title}: {message}");
}

pub fn open_external_url(url: &str) -> Result<(), String> {
    Command::new("xdg-open")
        .arg(url)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

pub fn open_path(path: &Path) -> Result<(), String> {
    Command::new("xdg-open")
        .arg(path)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

pub fn reveal_file_in_folder(path: &Path) -> Result<(), String> {
    let dir = path.parent().unwrap_or(path);
    open_path(dir)
}

pub fn get_markdown_file_assoc_status() -> MarkdownFileAssocStatus {
    MarkdownFileAssocStatus::default()
}

pub fn set_default_markdown_handler() -> Result<SetDefaultMarkdownResult, String> {
    Ok(SetDefaultMarkdownResult {
        status: MarkdownFileAssocStatus::default(),
        opened_system_settings: false,
    })
}

pub fn open_system_default_apps_settings() -> Result<(), String> {
    Ok(())
}

pub fn register_markdown_file_association() -> Result<bool, String> {
    Ok(false)
}

pub fn is_packaged_msix() -> bool {
    false
}

pub fn os_version_string() -> String {
    "linux_unknown".to_string()
}

pub fn open_system_startup_settings() -> Result<(), String> {
    Ok(())
}

pub fn open_microsoft_store_page() -> Result<(), String> {
    Ok(())
}

pub fn open_microsoft_store_review() -> Result<(), String> {
    open_external_url("https://apps.microsoft.com/detail/9P3XSNWM5Q2J")
}

pub fn detect_system_language_is_chinese() -> bool {
    for key in ["LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Ok(val) = std::env::var(key) {
            let trimmed = val.trim().to_ascii_lowercase();
            if !trimmed.is_empty() {
                return trimmed.starts_with("zh");
            }
        }
    }
    false
}
