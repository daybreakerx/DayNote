use std::path::Path;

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

/// Applies or clears a rounded-rectangle window clip region in physical window-local pixels.
/// `Some((left, top, right, bottom, corner_radius_px))` clips the window; `None` restores full bounds.
pub fn set_window_clip_rect(window: &WebviewWindow, rect: Option<(i32, i32, i32, i32, i32)>) {
    #[cfg(target_os = "windows")]
    windows::set_window_clip_rect(window, rect);

    #[cfg(target_os = "macos")]
    macos::set_window_clip_rect(window, rect);

    #[cfg(target_os = "linux")]
    linux::set_window_clip_rect(window, rect);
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
