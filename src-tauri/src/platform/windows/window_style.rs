use std::ptr;
use std::sync::OnceLock;

use tauri::{Manager, WebviewWindow};

use super::ffi::{
    DwmSetWindowAttribute, GetAsyncKeyState, GetWindow, IsWindow, IsWindowVisible, RtlGetVersion,
    SHQueryUserNotificationState, SetWindowPos, ShowWindow, Hwnd, OsVersionInfoW,
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, GWL_EXSTYLE, GW_HWNDPREV, HWND_TOPMOST,
    QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN, SWP_FRAMECHANGED,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOSIZE, SWP_NOZORDER, SW_HIDE,
    SW_SHOWNOACTIVATE, S_OK, VK_LBUTTON, VK_SHIFT, WS_EX_APPWINDOW, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
};
#[cfg(target_pointer_width = "64")]
use super::ffi::{GetWindowLongPtrW, SetWindowLongPtrW};
#[cfg(not(target_pointer_width = "64"))]
use super::ffi::{GetWindowLongW, SetWindowLongW};

static IS_WINDOWS_11_OR_LATER: OnceLock<bool> = OnceLock::new();
static WINDOWS_OS_VERSION_STRING: OnceLock<String> = OnceLock::new();

fn read_windows_version_info() -> Option<(u32, u32, u32)> {
    let mut info = OsVersionInfoW {
        dw_os_version_info_size: std::mem::size_of::<OsVersionInfoW>() as u32,
        dw_major_version: 0,
        dw_minor_version: 0,
        dw_build_number: 0,
        dw_platform_id: 0,
        sz_csd_version: [0; 128],
    };
    let status = unsafe { RtlGetVersion(&mut info) };
    if status == 0 {
        Some((
            info.dw_major_version,
            info.dw_minor_version,
            info.dw_build_number,
        ))
    } else {
        None
    }
}

pub fn format_windows_os_version(major: u32, minor: u32, build: u32) -> String {
    if major == 10 && build >= 22000 {
        format!("windows_11_{build}")
    } else if major == 10 {
        format!("windows_10_{build}")
    } else if major > 10 {
        format!("windows_{major}_{build}")
    } else {
        format!("windows_{major}.{minor}_{build}")
    }
}

pub fn os_version_string() -> String {
    WINDOWS_OS_VERSION_STRING
        .get_or_init(|| match read_windows_version_info() {
            Some((major, minor, build)) => format_windows_os_version(major, minor, build),
            None => "windows_unknown".to_string(),
        })
        .clone()
}

pub fn is_windows_11_or_later() -> bool {
    *IS_WINDOWS_11_OR_LATER.get_or_init(|| {
        match read_windows_version_info() {
            Some((major, _minor, build)) => major > 10 || (major == 10 && build >= 22000),
            None => true,
        }
    })
}

pub fn uses_css_rounded_frame() -> bool {
    !is_windows_11_or_later()
}

pub fn apply_rounded_window_corners(window: &WebviewWindow) {
    if let Ok(hwnd) = window.hwnd() {
        let preference = DWMWCP_ROUND;
        unsafe {
            let _ = DwmSetWindowAttribute(
                hwnd.0,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                &preference as *const u32 as *const core::ffi::c_void,
                std::mem::size_of::<u32>() as u32,
            );
        }
    }
}

fn apply_tool_window_style_sync(window: &WebviewWindow) {
    if let Ok(hwnd) = window.hwnd() {
        unsafe {
            if !hwnd.0.is_null() && IsWindow(hwnd.0) != 0 {
                let current = get_window_ex_style(hwnd.0);
                let desired = (current | (WS_EX_TOOLWINDOW as isize)) & !(WS_EX_APPWINDOW as isize);
                if desired != current {
                    set_window_ex_style(hwnd.0, desired);
                    SetWindowPos(
                        hwnd.0,
                        ptr::null_mut(),
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE
                            | SWP_NOSIZE
                            | SWP_NOZORDER
                            | SWP_NOACTIVATE
                            | SWP_NOOWNERZORDER
                            | SWP_FRAMECHANGED,
                    );
                }
            }
        }
    }
    let _ = window.set_skip_taskbar(true);
}

/// Enforces Win32 `WS_EX_TOOLWINDOW` (and clears `WS_EX_APPWINDOW`) together with
/// `ITaskbarList::DeleteTab` on the Win32 UI thread so it always runs strictly after any
/// preceding `window.show()` / `window.unminimize()` / `window.set_always_on_top()` whose
/// `tao::WindowFlags::apply_diff` resets `GWL_EXSTYLE` back to `WS_EX_APPWINDOW`.
pub fn apply_tool_window_style(window: &WebviewWindow) {
    let win = window.clone();
    if window
        .app_handle()
        .run_on_main_thread(move || {
            apply_tool_window_style_sync(&win);
        })
        .is_err()
    {
        apply_tool_window_style_sync(window);
    }
}

pub fn apply_sticky_window_style(window: &WebviewWindow) {
    // Keep sticky notes unobtrusive on the Windows taskbar; managed via system tray.
    apply_tool_window_style(window);
    if !uses_css_rounded_frame() {
        apply_rounded_window_corners(window);
    }
}

#[cfg(target_pointer_width = "64")]
unsafe fn get_window_ex_style(hwnd: Hwnd) -> isize {
    GetWindowLongPtrW(hwnd, GWL_EXSTYLE)
}

#[cfg(not(target_pointer_width = "64"))]
unsafe fn get_window_ex_style(hwnd: Hwnd) -> isize {
    GetWindowLongW(hwnd, GWL_EXSTYLE) as isize
}

#[cfg(target_pointer_width = "64")]
unsafe fn set_window_ex_style(hwnd: Hwnd, ex_style: isize) {
    let _ = SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex_style);
}

#[cfg(not(target_pointer_width = "64"))]
unsafe fn set_window_ex_style(hwnd: Hwnd, ex_style: isize) {
    let _ = SetWindowLongW(hwnd, GWL_EXSTYLE, ex_style as i32);
}

/// Returns true if `hwnd` has lost `WS_EX_TOPMOST` or sits behind any visible non-topmost window.
unsafe fn needs_topmost_reassert(hwnd: Hwnd) -> bool {
    let ex_style = get_window_ex_style(hwnd);
    if (ex_style & (WS_EX_TOPMOST as isize)) == 0 {
        return true;
    }

    let mut prev = GetWindow(hwnd, GW_HWNDPREV);
    let mut steps = 0usize;
    while !prev.is_null() && steps < 32 {
        steps += 1;
        if IsWindowVisible(prev) != 0 {
            let prev_ex = get_window_ex_style(prev);
            if (prev_ex & (WS_EX_TOPMOST as isize)) == 0 {
                return true;
            }
        }
        prev = GetWindow(prev, GW_HWNDPREV);
    }
    false
}

pub(super) unsafe fn ensure_hwnd_topmost_no_activate(hwnd: Hwnd) -> bool {
    if hwnd.is_null() || IsWindow(hwnd) == 0 || IsWindowVisible(hwnd) == 0 {
        return false;
    }
    if !needs_topmost_reassert(hwnd) {
        return false;
    }
    SetWindowPos(
        hwnd,
        HWND_TOPMOST,
        0,
        0,
        0,
        0,
        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
    );
    true
}

/// Toggles `WS_EX_NOACTIVATE` on a top-level window and flushes the frame cache.
/// Callers must NOT hold `DockManager`'s mutex while calling this (cross-thread `SetWindowPos`
/// synchronously messages the window's UI thread).
pub fn set_window_no_activate(window: &WebviewWindow, no_activate: bool) {
    let Ok(hwnd) = window.hwnd() else {
        return;
    };
    unsafe {
        if hwnd.0.is_null() || IsWindow(hwnd.0) == 0 {
            return;
        }
        let current = get_window_ex_style(hwnd.0);
        let flag = WS_EX_NOACTIVATE as isize;
        let desired = if no_activate {
            current | flag
        } else {
            current & !flag
        };
        if desired != current {
            set_window_ex_style(hwnd.0, desired);
            SetWindowPos(
                hwnd.0,
                ptr::null_mut(),
                0,
                0,
                0,
                0,
                SWP_NOMOVE
                    | SWP_NOSIZE
                    | SWP_NOZORDER
                    | SWP_NOACTIVATE
                    | SWP_NOOWNERZORDER
                    | SWP_FRAMECHANGED,
            );
        }
    }
}

pub fn is_fullscreen_app_active() -> bool {
    let mut state: i32 = 0;
    let hr = unsafe { SHQueryUserNotificationState(&mut state) };
    if hr != S_OK {
        return false;
    }
    matches!(
        state,
        QUNS_BUSY | QUNS_RUNNING_D3D_FULL_SCREEN | QUNS_PRESENTATION_MODE
    )
}

/// Reasserts `HWND_TOPMOST` without activating. Callers must NOT hold `DockManager`'s mutex
/// while calling this (cross-thread `SetWindowPos` synchronously messages the UI thread).
pub fn ensure_window_topmost_no_activate(window: &WebviewWindow) -> bool {
    let Ok(hwnd) = window.hwnd() else {
        return false;
    };
    unsafe { ensure_hwnd_topmost_no_activate(hwnd.0) }
}

pub fn show_window_no_activate_sync(window: &WebviewWindow) {
    // Apply WS_EX_TOOLWINDOW before showing so the window never flashes a taskbar button,
    // then reveal directly via Win32 `SW_SHOWNOACTIVATE` rather than `tao`'s `window.show()`,
    // which calls `ShowWindow(SW_SHOW)` (stealing focus) and overwrites `GWL_EXSTYLE`.
    apply_tool_window_style_sync(window);
    if let Ok(hwnd) = window.hwnd() {
        unsafe {
            if !hwnd.0.is_null() && IsWindow(hwnd.0) != 0 {
                ShowWindow(hwnd.0, SW_SHOWNOACTIVATE);
                return;
            }
        }
    }
    let _ = window.show();
    apply_tool_window_style_sync(window);
}

/// Shows a topmost floating window on the UI main thread without activating or stealing focus.
/// Restores any minimized/iconic state via `SW_SHOWNOACTIVATE` and unconditionally reasserts
/// `HWND_TOPMOST` so the window always renders above competing topmost or maximized apps.
pub fn show_topmost_window_no_activate_sync(window: &WebviewWindow) {
    apply_tool_window_style_sync(window);
    if let Ok(hwnd) = window.hwnd() {
        unsafe {
            if !hwnd.0.is_null() && IsWindow(hwnd.0) != 0 {
                ShowWindow(hwnd.0, SW_SHOWNOACTIVATE);
                SetWindowPos(
                    hwnd.0,
                    HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
                );
                return;
            }
        }
    }
    let _ = window.show();
    let _ = window.set_always_on_top(true);
    apply_tool_window_style_sync(window);
}

/// Unconditionally reasserts `HWND_TOPMOST` without stealing focus (for callers already on
/// the Win32 UI main thread).
pub fn raise_window_topmost_sync(window: &WebviewWindow) {
    if let Ok(hwnd) = window.hwnd() {
        unsafe {
            if !hwnd.0.is_null() && IsWindow(hwnd.0) != 0 {
                SetWindowPos(
                    hwnd.0,
                    HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
                );
                return;
            }
        }
    }
    let _ = window.set_always_on_top(true);
}

pub fn show_window_no_activate(window: &WebviewWindow) {
    let win = window.clone();
    if window
        .app_handle()
        .run_on_main_thread(move || {
            show_window_no_activate_sync(&win);
        })
        .is_err()
    {
        show_window_no_activate_sync(window);
    }
}

pub fn hide_window(window: &WebviewWindow) {
    let _ = window.hide();
    if let Ok(hwnd) = window.hwnd() {
        unsafe {
            ShowWindow(hwnd.0, SW_HIDE);
        }
    }
}

pub fn is_primary_mouse_down() -> bool {
    // High-order bit (0x8000) indicates the key/button is currently down.
    unsafe { ((GetAsyncKeyState(VK_LBUTTON) as u16) & 0x8000) != 0 }
}

pub fn is_shift_key_down() -> bool {
    // High-order bit (0x8000) indicates the Shift key is currently held down.
    unsafe { ((GetAsyncKeyState(VK_SHIFT) as u16) & 0x8000) != 0 }
}
