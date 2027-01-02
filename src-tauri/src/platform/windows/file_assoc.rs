use std::path::Path;
use std::ptr;

use crate::platform::{MarkdownFileAssocStatus, SetDefaultMarkdownResult};

use super::ffi::{
    to_wide_null, AssocQueryStringW, GetCurrentApplicationUserModelId, RegCloseKey,
    RegCreateKeyExW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, SHChangeNotify,
    ERROR_INSUFFICIENT_BUFFER, ERROR_SUCCESS, S_OK,
};
use super::shell::{is_packaged_msix, open_system_default_apps_settings};
use super::window_style::is_windows_11_or_later;

const HKEY_CURRENT_USER: isize = 0x8000_0001u32 as isize;
const KEY_QUERY_VALUE: u32 = 0x0001;
const KEY_SET_VALUE: u32 = 0x0002;
const KEY_CREATE_SUB_KEY: u32 = 0x0004;
const REG_SZ: u32 = 1;
const ASSOCF_NONE: u32 = 0;
const ASSOCSTR_EXECUTABLE: u32 = 2;
const ASSOCSTR_FRIENDLYAPPNAME: u32 = 4;
const SHCNE_ASSOCCHANGED: i32 = 0x0800_0000;
const SHCNF_IDLIST: u32 = 0x0000;

fn reg_read_hkcu_sz(sub_key: &str, value_name: Option<&str>) -> Option<String> {
    let sub_key_w = to_wide_null(sub_key);
    let mut hkey: isize = 0;
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            sub_key_w.as_ptr(),
            0,
            KEY_QUERY_VALUE,
            &mut hkey,
        )
    };
    if status != ERROR_SUCCESS {
        return None;
    }

    let val_name_w = value_name.map(to_wide_null);
    let val_ptr = val_name_w.as_ref().map_or(ptr::null(), |v| v.as_ptr());
    let mut data_type: u32 = 0;
    let mut byte_len: u32 = 0;
    let q1 = unsafe {
        RegQueryValueExW(
            hkey,
            val_ptr,
            ptr::null_mut(),
            &mut data_type,
            ptr::null_mut(),
            &mut byte_len,
        )
    };
    if q1 != ERROR_SUCCESS || byte_len == 0 {
        unsafe {
            let _ = RegCloseKey(hkey);
        }
        return None;
    }

    let u16_len = (byte_len as usize + 1) / 2;
    let mut buf = vec![0u16; u16_len];
    let q2 = unsafe {
        RegQueryValueExW(
            hkey,
            val_ptr,
            ptr::null_mut(),
            &mut data_type,
            buf.as_mut_ptr() as *mut u8,
            &mut byte_len,
        )
    };
    unsafe {
        let _ = RegCloseKey(hkey);
    }
    if q2 != ERROR_SUCCESS {
        return None;
    }
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    let s = String::from_utf16_lossy(&buf[..end]).trim().to_string();
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
}

fn assoc_query_string(ext: &str, str_type: u32) -> Option<String> {
    let ext_w = to_wide_null(ext);
    let mut len: u32 = 0;
    let hr1 = unsafe {
        AssocQueryStringW(
            ASSOCF_NONE,
            str_type,
            ext_w.as_ptr(),
            ptr::null(),
            ptr::null_mut(),
            &mut len,
        )
    };
    if hr1 < 0 || len == 0 {
        return None;
    }
    let mut buf = vec![0u16; len as usize];
    let hr2 = unsafe {
        AssocQueryStringW(
            ASSOCF_NONE,
            str_type,
            ext_w.as_ptr(),
            ptr::null(),
            buf.as_mut_ptr(),
            &mut len,
        )
    };
    if hr2 != S_OK {
        return None;
    }
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    let s = String::from_utf16_lossy(&buf[..end]).trim().to_string();
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
}

pub(super) fn current_application_user_model_id() -> Option<String> {
    let mut len: u32 = 0;
    let s1 = unsafe { GetCurrentApplicationUserModelId(&mut len, ptr::null_mut()) };
    if s1 != ERROR_INSUFFICIENT_BUFFER || len == 0 {
        return None;
    }
    let mut buf = vec![0u16; len as usize];
    let s2 = unsafe { GetCurrentApplicationUserModelId(&mut len, buf.as_mut_ptr()) };
    if s2 != ERROR_SUCCESS {
        return None;
    }
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    let s = String::from_utf16_lossy(&buf[..end]).trim().to_string();
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
}

fn has_user_choice_for_ext(ext: &str) -> bool {
    let legacy = format!(
        r"Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts\{ext}\UserChoice"
    );
    let latest = format!(
        r"Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts\{ext}\UserChoiceLatest\ProgId"
    );
    reg_read_hkcu_sz(&legacy, Some("ProgId")).is_some()
        || reg_read_hkcu_sz(&latest, Some("ProgId")).is_some()
}

pub fn get_markdown_file_assoc_status() -> MarkdownFileAssocStatus {
    let user_choice = reg_read_hkcu_sz(
        r"Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts\.md\UserChoiceLatest\ProgId",
        Some("ProgId"),
    )
    .or_else(|| {
        reg_read_hkcu_sz(
            r"Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts\.md\UserChoice",
            Some("ProgId"),
        )
    });

    let exe_str = assoc_query_string(".md", ASSOCSTR_EXECUTABLE);
    let friendly = assoc_query_string(".md", ASSOCSTR_FRIENDLYAPPNAME);

    let is_daynote_prog_id = user_choice
        .as_deref()
        .map(|p| p.eq_ignore_ascii_case("DayNote.Markdown"))
        .unwrap_or(false);
    let is_daynote_exe = exe_str
        .as_deref()
        .map(|p| {
            Path::new(p)
                .file_name()
                .and_then(|n| n.to_str())
                .map(|n| n.eq_ignore_ascii_case("daynote-desktop.exe"))
                .unwrap_or(false)
        })
        .unwrap_or(false);
    let is_default = is_daynote_prog_id || is_daynote_exe;

    let current_handler = if is_default {
        Some("DayNote".to_string())
    } else {
        friendly.or_else(|| {
            exe_str.as_deref().and_then(|p| {
                Path::new(p)
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .map(|s| s.to_string())
            })
        })
    };

    let can_set_directly =
        !is_default && !is_packaged_msix() && !cfg!(debug_assertions) && !has_user_choice_for_ext(".md");

    MarkdownFileAssocStatus {
        supported: true,
        is_default,
        current_handler,
        can_set_directly,
        deep_link_supported: is_windows_11_or_later(),
    }
}

pub fn set_default_markdown_handler() -> Result<SetDefaultMarkdownResult, String> {
    let _ = register_markdown_file_association();

    // When `.md` has never had a Windows UserChoice lock yet, setting the HKCU class default
    // takes effect immediately without requiring the user to leave DayNote.
    if !is_packaged_msix() && !cfg!(debug_assertions) && !has_user_choice_for_ext(".md") {
        let _ = reg_set_hkcu_sz(r"Software\Classes\.md", None, "DayNote.Markdown");
        if !has_user_choice_for_ext(".markdown") {
            let _ = reg_set_hkcu_sz(r"Software\Classes\.markdown", None, "DayNote.Markdown");
        }
        unsafe {
            SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, ptr::null(), ptr::null());
        }
        let status = get_markdown_file_assoc_status();
        if status.is_default {
            return Ok(SetDefaultMarkdownResult {
                status,
                opened_system_settings: false,
            });
        }
    }

    open_system_default_apps_settings()?;
    Ok(SetDefaultMarkdownResult {
        status: get_markdown_file_assoc_status(),
        opened_system_settings: true,
    })
}

fn reg_set_hkcu_sz(sub_key: &str, value_name: Option<&str>, data: &str) -> Result<bool, String> {
    if reg_read_hkcu_sz(sub_key, value_name).as_deref() == Some(data) {
        return Ok(false);
    }
    let sub_key_w = to_wide_null(sub_key);
    let mut hkey: isize = 0;
    let status = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            sub_key_w.as_ptr(),
            0,
            ptr::null_mut(),
            0,
            KEY_SET_VALUE | KEY_CREATE_SUB_KEY,
            ptr::null(),
            &mut hkey,
            ptr::null_mut(),
        )
    };
    if status != ERROR_SUCCESS {
        return Err(format!("RegCreateKeyExW({sub_key}) failed with code {status}"));
    }

    let val_name_w = value_name.map(to_wide_null);
    let data_w = to_wide_null(data);
    let byte_len = (data_w.len() * std::mem::size_of::<u16>()) as u32;
    let set_status = unsafe {
        RegSetValueExW(
            hkey,
            val_name_w.as_ref().map_or(ptr::null(), |v| v.as_ptr()),
            0,
            REG_SZ,
            data_w.as_ptr() as *const u8,
            byte_len,
        )
    };
    unsafe {
        let _ = RegCloseKey(hkey);
    }
    if set_status != ERROR_SUCCESS {
        return Err(format!("RegSetValueExW({sub_key}) failed with code {set_status}"));
    }
    Ok(true)
}

/// Registers DayNote as a per-user candidate Markdown handler under `HKCU\Software\Classes`
/// and `HKCU\Software\RegisteredApplications` (skipped on MSIX where AppxManifest handles it).
pub fn register_markdown_file_association() -> Result<bool, String> {
    if cfg!(debug_assertions) {
        return Ok(false);
    }
    if is_packaged_msix() {
        return Ok(true);
    }
    let exe_path = std::env::current_exe().map_err(|e| e.to_string())?;
    let exe_raw = exe_path.to_string_lossy();
    let exe = exe_raw.strip_prefix(r"\\?\").unwrap_or(&exe_raw);
    let default_icon_value = exe_path
        .parent()
        .map(|dir| dir.join("icons").join("markdown-file.ico"))
        .filter(|path| path.is_file())
        .map(|path| {
            let raw = path.to_string_lossy();
            let clean = raw.strip_prefix(r"\\?\").unwrap_or(&raw);
            format!("\"{clean}\",0")
        })
        .unwrap_or_else(|| format!("\"{exe}\",0"));
    let prog_id = "DayNote.Markdown";
    let mut changed = false;

    changed |= reg_set_hkcu_sz(
        &format!(r"Software\Classes\{prog_id}"),
        None,
        "Markdown Document",
    )?;
    changed |= reg_set_hkcu_sz(
        &format!(r"Software\Classes\{prog_id}\DefaultIcon"),
        None,
        &default_icon_value,
    )?;
    changed |= reg_set_hkcu_sz(
        &format!(r"Software\Classes\{prog_id}\shell\open\command"),
        None,
        &format!("\"{exe}\" \"%1\""),
    )?;

    for ext in [".md", ".markdown"] {
        changed |= reg_set_hkcu_sz(
            &format!(r"Software\Classes\{ext}\OpenWithProgids"),
            Some(prog_id),
            "",
        )?;
    }

    changed |= reg_set_hkcu_sz(
        r"Software\DayNote\Capabilities",
        Some("ApplicationName"),
        "DayNote",
    )?;
    changed |= reg_set_hkcu_sz(
        r"Software\DayNote\Capabilities",
        Some("ApplicationDescription"),
        "DayNote Markdown Editor & Sticky Notes",
    )?;
    for ext in [".md", ".markdown"] {
        changed |= reg_set_hkcu_sz(
            r"Software\DayNote\Capabilities\FileAssociations",
            Some(ext),
            prog_id,
        )?;
    }
    changed |= reg_set_hkcu_sz(
        r"Software\RegisteredApplications",
        Some("DayNote"),
        r"Software\DayNote\Capabilities",
    )?;

    if changed {
        unsafe {
            SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, ptr::null(), ptr::null());
        }
    }
    Ok(true)
}
