use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::ptr;

use tauri::WebviewWindow;

const VK_LBUTTON: i32 = 0x01;
const SW_SHOWNORMAL: i32 = 1;

#[link(name = "user32")]
extern "system" {
    fn GetAsyncKeyState(vkey: i32) -> i16;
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

fn to_wide_null(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(Some(0)).collect()
}

pub fn apply_sticky_window_style(window: &WebviewWindow) {
    // Keep sticky notes unobtrusive on the Windows taskbar; managed via system tray.
    let _ = window.set_skip_taskbar(true);
}

pub fn is_primary_mouse_down() -> bool {
    // High-order bit (0x8000) indicates the key/button is currently down.
    unsafe { ((GetAsyncKeyState(VK_LBUTTON) as u16) & 0x8000) != 0 }
}

pub fn open_external_url(url: &str) -> Result<(), String> {
    let op = to_wide_null("open");
    let file = to_wide_null(url);
    let result = unsafe {
        ShellExecuteW(
            ptr::null_mut(),
            op.as_ptr(),
            file.as_ptr(),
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
