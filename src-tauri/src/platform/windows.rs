use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::ptr;

use tauri::WebviewWindow;

const VK_LBUTTON: i32 = 0x01;
const SW_SHOWNORMAL: i32 = 1;
const SW_SHOWNOACTIVATE: i32 = 4;
const ERROR_SUCCESS: i32 = 0;
const ERROR_INSUFFICIENT_BUFFER: i32 = 122;

#[link(name = "user32")]
extern "system" {
    fn GetAsyncKeyState(vkey: i32) -> i16;
    fn ShowWindow(hwnd: *mut core::ffi::c_void, n_cmd_show: i32) -> i32;
    fn SetWindowRgn(hwnd: *mut core::ffi::c_void, hrgn: *mut core::ffi::c_void, b_redraw: i32)
        -> i32;
}

#[link(name = "gdi32")]
extern "system" {
    fn CreateRoundRectRgn(
        x1: i32,
        y1: i32,
        x2: i32,
        y2: i32,
        w: i32,
        h: i32,
    ) -> *mut core::ffi::c_void;
    fn DeleteObject(ho: *mut core::ffi::c_void) -> i32;
}

#[link(name = "shell32")]
extern "system" {
    fn ShellExecuteW(
        hwnd: *mut core::ffi::c_void,
        lp_operation: *const u16,
        lp_file: *const u16,
        lp_parameters: *const u16,
        lp_directory: *const u16,
        n_show_cmd: i32,
    ) -> usize;
}

#[link(name = "kernel32")]
extern "system" {
    fn GetCurrentPackageFullName(
        package_full_name_length: *mut u32,
        package_full_name: *mut u16,
    ) -> i32;
}

fn to_wide_null(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(Some(0)).collect()
}

fn path_to_wide_null(path: &Path) -> Vec<u16> {
    path.as_os_str().encode_wide().chain(Some(0)).collect()
}

pub fn apply_sticky_window_style(window: &WebviewWindow) {
    // Keep sticky notes unobtrusive on the Windows taskbar; managed via system tray.
    let _ = window.set_skip_taskbar(true);
}

pub fn set_window_clip_rect(window: &WebviewWindow, rect: Option<(i32, i32, i32, i32, i32)>) {
    let Ok(hwnd) = window.hwnd() else {
        return;
    };
    unsafe {
        match rect {
            Some((left, top, right, bottom, radius)) => {
                let diameter = radius.max(0).saturating_mul(2);
                let rgn = CreateRoundRectRgn(left, top, right, bottom, diameter, diameter);
                if !rgn.is_null() {
                    let applied = SetWindowRgn(hwnd.0, rgn, 1);
                    if applied == 0 {
                        DeleteObject(rgn);
                    }
                }
            }
            None => {
                SetWindowRgn(hwnd.0, ptr::null_mut(), 1);
            }
        }
    }
}

pub fn show_window_no_activate(window: &WebviewWindow) {
    let _ = window.set_skip_taskbar(true);
    if let Ok(hwnd) = window.hwnd() {
        unsafe {
            ShowWindow(hwnd.0, SW_SHOWNOACTIVATE);
        }
    } else {
        let _ = window.show();
    }
    let _ = window.set_skip_taskbar(true);
}

pub fn is_primary_mouse_down() -> bool {
    // High-order bit (0x8000) indicates the key/button is currently down.
    unsafe { ((GetAsyncKeyState(VK_LBUTTON) as u16) & 0x8000) != 0 }
}

fn shell_open(file_wide: &[u16]) -> Result<(), String> {
    let op = to_wide_null("open");
    let result = unsafe {
        ShellExecuteW(
            ptr::null_mut(),
            op.as_ptr(),
            file_wide.as_ptr(),
            ptr::null(),
            ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    if result > 32 {
        Ok(())
    } else {
        Err(format!("ShellExecuteW failed with code {result}"))
    }
}

pub fn open_external_url(url: &str) -> Result<(), String> {
    shell_open(&to_wide_null(url))
}

pub fn open_path(path: &Path) -> Result<(), String> {
    shell_open(&path_to_wide_null(path))
}

/// Detects whether the current process is running inside an MSIX package by querying
/// `GetCurrentPackageFullName`. `ERROR_SUCCESS` (0) means the process has package identity.
pub fn is_packaged_msix() -> bool {
    let mut length: u32 = 0;
    let status = unsafe { GetCurrentPackageFullName(&mut length, ptr::null_mut()) };
    if status == ERROR_SUCCESS {
        return true;
    }
    if status == ERROR_INSUFFICIENT_BUFFER && length > 0 {
        let mut buffer = vec![0u16; length as usize];
        let status = unsafe { GetCurrentPackageFullName(&mut length, buffer.as_mut_ptr()) };
        return status == ERROR_SUCCESS;
    }
    false
}

pub fn open_system_startup_settings() -> Result<(), String> {
    shell_open(&to_wide_null("ms-settings:startupapps"))
}

pub fn open_microsoft_store_page() -> Result<(), String> {
    shell_open(&to_wide_null("ms-windows-store://pdp/?ProductId=9P3XSNWM5Q2J"))
}
