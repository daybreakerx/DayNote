use std::path::Path;
use std::ptr;

use super::ffi::{
    path_to_wide_null, to_wide_null, GetCurrentPackageFullName, GetFileAttributesW,
    GetUserDefaultUILanguage, MessageBoxW, MoveFileExW, ReplaceFileW, SetFileAttributesW,
    ShellExecuteW, ERROR_INSUFFICIENT_BUFFER, ERROR_SUCCESS, MB_ICONERROR, MB_OK, SW_SHOWNORMAL,
};
use super::file_assoc::current_application_user_model_id;
use super::window_style::is_windows_11_or_later;

pub fn set_hidden_file_attribute(path: &Path) {
    const FILE_ATTRIBUTE_HIDDEN: u32 = 0x0000_0002;
    let wide = path_to_wide_null(path);
    unsafe {
        let _ = SetFileAttributesW(wide.as_ptr(), FILE_ATTRIBUTE_HIDDEN);
    }
}

/// Atomically replaces `target` with `tmp_path` without creating any `.bak` file.
/// Tries `ReplaceFileW` (preserving target metadata/ACLs when target exists) and falls back
/// to `MoveFileExW(MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH)` while restoring
/// non-hidden attributes so the hidden temp file never turns the user's file hidden.
pub fn atomic_replace_file(tmp_path: &Path, target: &Path) -> std::io::Result<()> {
    const INVALID_FILE_ATTRIBUTES: u32 = u32::MAX;
    const FILE_ATTRIBUTE_HIDDEN: u32 = 0x0000_0002;
    const FILE_ATTRIBUTE_NORMAL: u32 = 0x0000_0080;
    const REPLACEFILE_IGNORE_MERGE_ERRORS: u32 = 0x0000_0002;
    const MOVEFILE_REPLACE_EXISTING: u32 = 0x0000_0001;
    const MOVEFILE_WRITE_THROUGH: u32 = 0x0000_0008;

    let tmp_wide = path_to_wide_null(tmp_path);
    let target_wide = path_to_wide_null(target);

    let existing_attrs = unsafe { GetFileAttributesW(target_wide.as_ptr()) };
    if existing_attrs != INVALID_FILE_ATTRIBUTES {
        let replaced = unsafe {
            ReplaceFileW(
                target_wide.as_ptr(),
                tmp_wide.as_ptr(),
                std::ptr::null(),
                REPLACEFILE_IGNORE_MERGE_ERRORS,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        if replaced != 0 {
            return Ok(());
        }
    }

    let moved = unsafe {
        MoveFileExW(
            tmp_wide.as_ptr(),
            target_wide.as_ptr(),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    };
    if moved != 0 {
        // `tmp_path` was marked HIDDEN before replacement; ensure the final target file
        // inherits its previous visibility (or stays visible when newly created).
        let desired_attrs = if existing_attrs != INVALID_FILE_ATTRIBUTES {
            existing_attrs
        } else {
            let current = unsafe { GetFileAttributesW(target_wide.as_ptr()) };
            if current != INVALID_FILE_ATTRIBUTES {
                let cleared = current & !FILE_ATTRIBUTE_HIDDEN;
                if cleared == 0 {
                    FILE_ATTRIBUTE_NORMAL
                } else {
                    cleared
                }
            } else {
                FILE_ATTRIBUTE_NORMAL
            }
        };
        unsafe {
            let _ = SetFileAttributesW(target_wide.as_ptr(), desired_attrs);
        }
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}

pub fn show_fatal_error_dialog(title: &str, message: &str) {
    let title_w = to_wide_null(title);
    let msg_w = to_wide_null(message);
    unsafe {
        let _ = MessageBoxW(
            ptr::null_mut(),
            msg_w.as_ptr(),
            title_w.as_ptr(),
            MB_OK | MB_ICONERROR,
        );
    }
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

pub fn reveal_file_in_folder(path: &Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    let display = path.to_string_lossy();
    let stripped = display.strip_prefix(r"\\?\").unwrap_or(&display);
    std::process::Command::new("explorer.exe")
        .raw_arg(format!("/select,\"{stripped}\""))
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

pub fn open_system_default_apps_settings() -> Result<(), String> {
    if is_windows_11_or_later() {
        if is_packaged_msix() {
            if let Some(aumid) = current_application_user_model_id() {
                let encoded: String =
                    url::form_urlencoded::byte_serialize(aumid.as_bytes()).collect();
                let uri = format!("ms-settings:defaultapps?registeredAUMID={encoded}");
                if shell_open(&to_wide_null(&uri)).is_ok() {
                    return Ok(());
                }
            }
        } else {
            let uri = "ms-settings:defaultapps?registeredAppUser=DayNote";
            if shell_open(&to_wide_null(uri)).is_ok() {
                return Ok(());
            }
        }
    }
    shell_open(&to_wide_null("ms-settings:defaultapps"))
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

pub fn open_microsoft_store_review() -> Result<(), String> {
    shell_open(&to_wide_null("ms-windows-store://review/?ProductId=9P3XSNWM5Q2J"))
}

pub fn detect_system_language_is_chinese() -> bool {
    // Primary language ID for Chinese (LANG_CHINESE) is 0x04.
    let lang_id = unsafe { GetUserDefaultUILanguage() };
    (lang_id & 0x03ff) == 0x04
}
