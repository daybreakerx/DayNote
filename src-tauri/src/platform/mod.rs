use std::path::Path;

use daynote_core::DockEdge;
use tauri::{AppHandle, WebviewWindow};

mod render;
#[cfg(test)]
mod tests;

#[cfg(target_os = "windows")]
mod windows;

#[cfg(target_os = "macos")]
mod macos;

#[cfg(target_os = "linux")]
mod linux;

pub use render::compute_native_tooltip_position;
#[cfg_attr(not(target_os = "windows"), allow(unused_imports))]
pub(crate) use render::{
    apply_alpha_mask_and_premultiply, render_dock_handle_bgra, render_native_tooltip_background,
    TooltipBadgeRect,
};

pub const WIN10_POPUP_SHADOW_PAD: f64 = 8.0;

/// Visual specification for a native docked-edge bookmark handle window in physical pixels.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DockHandleVisual {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub edge: DockEdge,
    pub corner_radius_px: i32,
    pub colors_rgb: Vec<(u8, u8, u8)>,
    pub border_rgb: (u8, u8, u8),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeTooltipAlign {
    Start,
    Center,
    End,
}

impl NativeTooltipAlign {
    pub fn from_str_lossy(raw: &str) -> Self {
        match raw {
            "start" => Self::Start,
            "end" => Self::End,
            _ => Self::Center,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeTooltipSide {
    Top,
    Bottom,
    Left,
    Right,
}

impl NativeTooltipSide {
    pub fn from_str_lossy(raw: &str) -> Self {
        match raw {
            "top" => Self::Top,
            "left" => Self::Left,
            "right" => Self::Right,
            _ => Self::Bottom,
        }
    }
}

/// Physical-pixel anchor and text specification for a native layered popup tooltip.
#[derive(Debug, Clone, PartialEq)]
pub struct NativeTooltipVisual {
    pub owner_label: String,
    pub tooltip_id: String,
    pub content: String,
    pub shortcut: Option<String>,
    pub anchor_x_phys: i32,
    pub anchor_w_phys: i32,
    pub win_top_phys: i32,
    pub win_bottom_phys: i32,
    pub work_x: i32,
    pub work_y: i32,
    pub work_width: i32,
    pub work_height: i32,
    pub scale: f64,
    pub align: NativeTooltipAlign,
    pub preferred_side: NativeTooltipSide,
}

/// Marks a temporary file as hidden on platforms that use file attributes (Windows).
pub fn set_hidden_file_attribute(path: &Path) {
    #[cfg(target_os = "windows")]
    windows::set_hidden_file_attribute(path);
    #[cfg(not(target_os = "windows"))]
    let _ = path;
}

/// Atomically replaces `target` with `tmp_path` without leaving a `.bak` file.
pub fn atomic_replace_file(tmp_path: &Path, target: &Path) -> std::io::Result<()> {
    #[cfg(target_os = "windows")]
    {
        return windows::atomic_replace_file(tmp_path, target);
    }
    #[cfg(not(target_os = "windows"))]
    {
        std::fs::rename(tmp_path, target)
    }
}

/// Returns true when the current OS requires transparent CSS rounded corners (Windows 10)
/// instead of native DWM window corner rounding (Windows 11+).
pub fn uses_css_rounded_frame() -> bool {
    #[cfg(target_os = "windows")]
    {
        return windows::uses_css_rounded_frame();
    }
    #[cfg(target_os = "macos")]
    {
        return macos::uses_css_rounded_frame();
    }
    #[cfg(target_os = "linux")]
    {
        return linux::uses_css_rounded_frame();
    }
    #[allow(unreachable_code)]
    false
}

/// Logical outer padding reserved around popup/panel cards for CSS drop-shadows on Windows 10.
pub fn popup_shadow_pad_logical() -> f64 {
    if uses_css_rounded_frame() {
        WIN10_POPUP_SHADOW_PAD
    } else {
        0.0
    }
}

/// Applies native rounded window corners on platforms that support it (e.g. Windows 11 DWM).
pub fn apply_rounded_window_corners(window: &WebviewWindow) {
    #[cfg(target_os = "windows")]
    windows::apply_rounded_window_corners(window);

    #[cfg(target_os = "macos")]
    macos::apply_rounded_window_corners(window);

    #[cfg(target_os = "linux")]
    linux::apply_rounded_window_corners(window);
}

/// Suppresses taskbar representation for floating/popup windows (Win32 `WS_EX_TOOLWINDOW` +
/// `set_skip_taskbar(true)` on Windows, `set_skip_taskbar(true)` on Linux).
pub fn apply_tool_window_style(window: &WebviewWindow) {
    #[cfg(target_os = "windows")]
    windows::apply_tool_window_style(window);

    #[cfg(target_os = "macos")]
    macos::apply_tool_window_style(window);

    #[cfg(target_os = "linux")]
    linux::apply_tool_window_style(window);
}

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

/// Creates or updates a lightweight native edge-tag popup window for a docked-hidden sticky note.
pub fn show_or_update_dock_handle(app: &AppHandle, key: &str, visual: DockHandleVisual) {
    #[cfg(target_os = "windows")]
    windows::show_or_update_dock_handle(app, key, visual);

    #[cfg(target_os = "macos")]
    macos::show_or_update_dock_handle(app, key, visual);

    #[cfg(target_os = "linux")]
    linux::show_or_update_dock_handle(app, key, visual);
}

/// Destroys the native edge-tag popup window associated with `key`, if any.
pub fn remove_dock_handle(app: &AppHandle, key: &str) {
    #[cfg(target_os = "windows")]
    windows::remove_dock_handle(app, key);

    #[cfg(target_os = "macos")]
    macos::remove_dock_handle(app, key);

    #[cfg(target_os = "linux")]
    linux::remove_dock_handle(app, key);
}

/// Destroys all active native edge-tag popup windows.
pub fn clear_all_dock_handles(app: &AppHandle) {
    #[cfg(target_os = "windows")]
    windows::clear_all_dock_handles(app);

    #[cfg(target_os = "macos")]
    macos::clear_all_dock_handles(app);

    #[cfg(target_os = "linux")]
    linux::clear_all_dock_handles(app);
}

/// Shows or updates the singleton native layered tooltip window.
/// Returns `Ok(true)` when handled natively (Windows) or `Ok(false)` to fall back to DOM tooltips.
pub fn show_native_tooltip(
    app: &AppHandle,
    visual: NativeTooltipVisual,
) -> Result<bool, String> {
    #[cfg(target_os = "windows")]
    {
        return windows::show_native_tooltip(app, visual);
    }
    #[cfg(target_os = "macos")]
    {
        return macos::show_native_tooltip(app, visual);
    }
    #[cfg(target_os = "linux")]
    {
        return linux::show_native_tooltip(app, visual);
    }
    #[allow(unreachable_code)]
    Ok(false)
}

/// Hides the native tooltip if owned by `owner_label` (and matching `tooltip_id` when `Some`).
pub fn hide_native_tooltip(app: &AppHandle, owner_label: &str, tooltip_id: Option<&str>) {
    #[cfg(target_os = "windows")]
    windows::hide_native_tooltip(app, owner_label, tooltip_id);

    #[cfg(target_os = "macos")]
    macos::hide_native_tooltip(app, owner_label, tooltip_id);

    #[cfg(target_os = "linux")]
    linux::hide_native_tooltip(app, owner_label, tooltip_id);
}

/// Hides the native tooltip if currently owned by `owner_label`.
pub fn hide_native_tooltip_for_owner(owner_label: &str) {
    #[cfg(target_os = "windows")]
    windows::hide_native_tooltip_for_owner(owner_label);

    #[cfg(target_os = "macos")]
    macos::hide_native_tooltip_for_owner(owner_label);

    #[cfg(target_os = "linux")]
    linux::hide_native_tooltip_for_owner(owner_label);
}

/// Destroys the singleton native tooltip window during application shutdown.
pub fn destroy_native_tooltip() {
    #[cfg(target_os = "windows")]
    windows::destroy_native_tooltip();

    #[cfg(target_os = "macos")]
    macos::destroy_native_tooltip();

    #[cfg(target_os = "linux")]
    linux::destroy_native_tooltip();
}

/// Toggles whether a visible top-level window can receive passive OS focus/activation
/// (used on Windows in Strip docked-hidden mode so minimizing other windows never steals
/// activation onto the edge strip and falsely expands it).
pub fn set_window_no_activate(window: &WebviewWindow, no_activate: bool) {
    #[cfg(target_os = "windows")]
    windows::set_window_no_activate(window, no_activate);

    #[cfg(target_os = "macos")]
    macos::set_window_no_activate(window, no_activate);

    #[cfg(target_os = "linux")]
    linux::set_window_no_activate(window, no_activate);
}

/// Returns true when a fullscreen application, D3D game, or presentation mode is currently active
/// so background topmost healing avoids interrupting fullscreen playback.
pub fn is_fullscreen_app_active() -> bool {
    #[cfg(target_os = "windows")]
    {
        return windows::is_fullscreen_app_active();
    }
    #[cfg(target_os = "macos")]
    {
        return macos::is_fullscreen_app_active();
    }
    #[cfg(target_os = "linux")]
    {
        return linux::is_fullscreen_app_active();
    }
    #[allow(unreachable_code)]
    false
}

/// Reasserts `HWND_TOPMOST` without activating or stealing focus when a visible window has lost
/// topmost status or drifted behind non-topmost windows. Returns true if reasserted.
pub fn ensure_window_topmost_no_activate(window: &WebviewWindow) -> bool {
    #[cfg(target_os = "windows")]
    {
        return windows::ensure_window_topmost_no_activate(window);
    }
    #[cfg(target_os = "macos")]
    {
        return macos::ensure_window_topmost_no_activate(window);
    }
    #[cfg(target_os = "linux")]
    {
        return linux::ensure_window_topmost_no_activate(window);
    }
    #[allow(unreachable_code)]
    false
}

/// Reasserts `HWND_TOPMOST` without activating on a native Tag-mode edge handle window if needed.
pub fn ensure_dock_handle_topmost(app: &AppHandle, key: &str) {
    #[cfg(target_os = "windows")]
    windows::ensure_dock_handle_topmost(app, key);

    #[cfg(target_os = "macos")]
    macos::ensure_dock_handle_topmost(app, key);

    #[cfg(target_os = "linux")]
    linux::ensure_dock_handle_topmost(app, key);
}

/// Shows a window without activating or stealing keyboard focus where supported.
pub fn show_window_no_activate(window: &WebviewWindow) {
    #[cfg(target_os = "windows")]
    windows::show_window_no_activate(window);

    #[cfg(target_os = "macos")]
    macos::show_window_no_activate(window);

    #[cfg(target_os = "linux")]
    linux::show_window_no_activate(window);
}

/// Same as `show_window_no_activate`, for callers already running on the main UI thread.
#[allow(dead_code)]
pub fn show_window_no_activate_on_main_thread(window: &WebviewWindow) {
    #[cfg(target_os = "windows")]
    windows::show_window_no_activate_sync(window);

    #[cfg(target_os = "macos")]
    macos::show_window_no_activate(window);

    #[cfg(target_os = "linux")]
    linux::show_window_no_activate(window);
}

/// Shows a topmost popup window without stealing focus and unconditionally reasserts topmost
/// Z-order, for callers already running on the main UI thread.
pub fn show_topmost_window_no_activate_on_main_thread(window: &WebviewWindow) {
    #[cfg(target_os = "windows")]
    windows::show_topmost_window_no_activate_sync(window);

    #[cfg(target_os = "macos")]
    macos::show_topmost_window_no_activate(window);

    #[cfg(target_os = "linux")]
    linux::show_topmost_window_no_activate(window);
}

/// Unconditionally reasserts topmost Z-order without stealing focus, for callers already running
/// on the main UI thread.
pub fn raise_window_topmost_on_main_thread(window: &WebviewWindow) {
    #[cfg(target_os = "windows")]
    windows::raise_window_topmost_sync(window);

    #[cfg(target_os = "macos")]
    macos::raise_window_topmost(window);

    #[cfg(target_os = "linux")]
    linux::raise_window_topmost(window);
}

/// Hides a window reliably across platforms, syncing framework state and native visibility.
pub fn hide_window(window: &WebviewWindow) {
    hide_native_tooltip_for_owner(window.label());

    #[cfg(target_os = "windows")]
    windows::hide_window(window);

    #[cfg(target_os = "macos")]
    macos::hide_window(window);

    #[cfg(target_os = "linux")]
    linux::hide_window(window);
}

/// Returns true if the primary mouse button is currently held down (used to avoid
/// triggering edge auto-dock or auto-hide mid-drag during OS modal move/resize loops).
pub fn is_primary_mouse_down() -> bool {
    #[cfg(target_os = "windows")]
    {
        return windows::is_primary_mouse_down();
    }
    #[cfg(target_os = "macos")]
    {
        return macos::is_primary_mouse_down();
    }
    #[cfg(target_os = "linux")]
    {
        return linux::is_primary_mouse_down();
    }
    #[allow(unreachable_code)]
    false
}

/// Returns true if a Shift key is currently held down (used at startup to manually enter Safe Mode).
pub fn is_shift_key_down() -> bool {
    #[cfg(target_os = "windows")]
    {
        return windows::is_shift_key_down();
    }
    #[cfg(target_os = "macos")]
    {
        return macos::is_shift_key_down();
    }
    #[cfg(target_os = "linux")]
    {
        return linux::is_shift_key_down();
    }
    #[allow(unreachable_code)]
    false
}

/// Displays a native modal fatal error dialog (Windows MessageBoxW) or prints to stderr on
/// non-Windows platforms when the app cannot initialize WebView2 / Tauri runtime.
pub fn show_fatal_error_dialog(title: &str, message: &str) {
    #[cfg(target_os = "windows")]
    windows::show_fatal_error_dialog(title, message);

    #[cfg(target_os = "macos")]
    macos::show_fatal_error_dialog(title, message);

    #[cfg(target_os = "linux")]
    linux::show_fatal_error_dialog(title, message);
}

/// Opens an external HTTP/HTTPS URL in the user's default browser.
/// Strictly validates the URL scheme (case-insensitive) to prevent arbitrary local protocol or file execution.
pub fn open_external_url(url: &str) -> Result<(), String> {
    let trimmed = url.trim();
    let lower = trimmed.to_ascii_lowercase();
    if !(lower.starts_with("https://") || lower.starts_with("http://")) {
        return Err("Only http:// and https:// URLs are allowed".to_string());
    }
    if trimmed.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err("URL contains invalid control or whitespace characters".to_string());
    }

    #[cfg(target_os = "windows")]
    {
        return windows::open_external_url(trimmed);
    }
    #[cfg(target_os = "macos")]
    {
        return macos::open_external_url(trimmed);
    }
    #[cfg(target_os = "linux")]
    {
        return linux::open_external_url(trimmed);
    }
    #[allow(unreachable_code)]
    Err("Unsupported platform".to_string())
}

/// Opens a local file/directory path with the system default file manager.
pub fn open_path(path: &Path) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        return windows::open_path(path);
    }
    #[cfg(target_os = "macos")]
    {
        return macos::open_path(path);
    }
    #[cfg(target_os = "linux")]
    {
        return linux::open_path(path);
    }
    #[allow(unreachable_code)]
    Err("Unsupported platform".to_string())
}

pub fn reveal_file_in_folder(path: &Path) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        return windows::reveal_file_in_folder(path);
    }
    #[cfg(target_os = "macos")]
    {
        return macos::reveal_file_in_folder(path);
    }
    #[cfg(target_os = "linux")]
    {
        return linux::reveal_file_in_folder(path);
    }
    #[allow(unreachable_code)]
    Err("Unsupported platform".to_string())
}

#[derive(Debug, Clone, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MarkdownFileAssocStatus {
    pub supported: bool,
    pub is_default: bool,
    pub current_handler: Option<String>,
    pub can_set_directly: bool,
    pub deep_link_supported: bool,
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SetDefaultMarkdownResult {
    pub status: MarkdownFileAssocStatus,
    pub opened_system_settings: bool,
}

pub fn get_markdown_file_assoc_status() -> MarkdownFileAssocStatus {
    #[cfg(target_os = "windows")]
    {
        return windows::get_markdown_file_assoc_status();
    }
    #[cfg(target_os = "macos")]
    {
        return macos::get_markdown_file_assoc_status();
    }
    #[cfg(target_os = "linux")]
    {
        return linux::get_markdown_file_assoc_status();
    }
    #[allow(unreachable_code)]
    MarkdownFileAssocStatus::default()
}

pub fn set_default_markdown_handler() -> Result<SetDefaultMarkdownResult, String> {
    #[cfg(target_os = "windows")]
    {
        return windows::set_default_markdown_handler();
    }
    #[cfg(target_os = "macos")]
    {
        return macos::set_default_markdown_handler();
    }
    #[cfg(target_os = "linux")]
    {
        return linux::set_default_markdown_handler();
    }
    #[allow(unreachable_code)]
    Ok(SetDefaultMarkdownResult {
        status: MarkdownFileAssocStatus::default(),
        opened_system_settings: false,
    })
}

pub fn open_system_default_apps_settings() -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        return windows::open_system_default_apps_settings();
    }
    #[cfg(target_os = "macos")]
    {
        return macos::open_system_default_apps_settings();
    }
    #[cfg(target_os = "linux")]
    {
        return linux::open_system_default_apps_settings();
    }
    #[allow(unreachable_code)]
    Ok(())
}

pub fn register_markdown_file_association() -> Result<bool, String> {
    #[cfg(target_os = "windows")]
    {
        return windows::register_markdown_file_association();
    }
    #[cfg(target_os = "macos")]
    {
        return macos::register_markdown_file_association();
    }
    #[cfg(target_os = "linux")]
    {
        return linux::register_markdown_file_association();
    }
    #[allow(unreachable_code)]
    Ok(false)
}

/// Returns true when running as a packaged Microsoft Store (MSIX) app on Windows.
pub fn is_packaged_msix() -> bool {
    #[cfg(target_os = "windows")]
    {
        return windows::is_packaged_msix();
    }
    #[cfg(target_os = "macos")]
    {
        return macos::is_packaged_msix();
    }
    #[cfg(target_os = "linux")]
    {
        return linux::is_packaged_msix();
    }
    #[allow(unreachable_code)]
    false
}

/// Returns a sanitized OS major/build version token matching `^[a-z0-9_.-]{1,48}$`
/// (e.g. `windows_11_26100` or `windows_10_19045`).
pub fn os_version_string() -> String {
    #[cfg(target_os = "windows")]
    {
        return windows::os_version_string();
    }
    #[cfg(target_os = "macos")]
    {
        return macos::os_version_string();
    }
    #[cfg(target_os = "linux")]
    {
        return linux::os_version_string();
    }
    #[allow(unreachable_code)]
    "unknown".to_string()
}

/// Opens the OS "startup apps" settings page where supported.
pub fn open_system_startup_settings() -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        return windows::open_system_startup_settings();
    }
    #[cfg(target_os = "macos")]
    {
        return macos::open_system_startup_settings();
    }
    #[cfg(target_os = "linux")]
    {
        return linux::open_system_startup_settings();
    }
    #[allow(unreachable_code)]
    Ok(())
}

/// Opens the Microsoft Store product page for DayNote where supported.
pub fn open_microsoft_store_page() -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        return windows::open_microsoft_store_page();
    }
    #[cfg(target_os = "macos")]
    {
        return macos::open_microsoft_store_page();
    }
    #[cfg(target_os = "linux")]
    {
        return linux::open_microsoft_store_page();
    }
    #[allow(unreachable_code)]
    Ok(())
}

/// Opens the Microsoft Store review dialog for DayNote (falls back to web Store page off Windows).
pub fn open_microsoft_store_review() -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        return windows::open_microsoft_store_review();
    }
    #[cfg(target_os = "macos")]
    {
        return macos::open_microsoft_store_review();
    }
    #[cfg(target_os = "linux")]
    {
        return linux::open_microsoft_store_review();
    }
    #[allow(unreachable_code)]
    Ok(())
}

pub fn detect_system_language_is_chinese() -> bool {
    #[cfg(target_os = "windows")]
    {
        windows::detect_system_language_is_chinese()
    }
    #[cfg(target_os = "macos")]
    {
        macos::detect_system_language_is_chinese()
    }
    #[cfg(target_os = "linux")]
    {
        linux::detect_system_language_is_chinese()
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    {
        false
    }
}
