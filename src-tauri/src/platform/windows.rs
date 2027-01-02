use std::collections::HashMap;
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

use tauri::{AppHandle, Manager, WebviewWindow};

use super::{
    apply_alpha_mask_and_premultiply, compute_native_tooltip_position, render_dock_handle_bgra,
    render_native_tooltip_background, DockHandleVisual, MarkdownFileAssocStatus,
    NativeTooltipVisual, SetDefaultMarkdownResult, TooltipBadgeRect,
};

type Hwnd = *mut core::ffi::c_void;
type Hinstance = *mut core::ffi::c_void;
type Hicon = *mut core::ffi::c_void;
type Hcursor = *mut core::ffi::c_void;
type Hbrush = *mut core::ffi::c_void;
type Hmenu = *mut core::ffi::c_void;
type Hdc = *mut core::ffi::c_void;
type Hbitmap = *mut core::ffi::c_void;
type Hfont = *mut core::ffi::c_void;
type Hgdiobj = *mut core::ffi::c_void;
type WndProc = unsafe extern "system" fn(Hwnd, u32, usize, isize) -> isize;

const VK_LBUTTON: i32 = 0x01;
const VK_SHIFT: i32 = 0x10;
const MB_OK: u32 = 0x0000_0000;
const MB_ICONERROR: u32 = 0x0000_0010;
const SW_HIDE: i32 = 0;
const SW_SHOWNORMAL: i32 = 1;
const SW_SHOWNOACTIVATE: i32 = 4;
const ERROR_SUCCESS: i32 = 0;
const ERROR_INSUFFICIENT_BUFFER: i32 = 122;
const ERROR_CLASS_ALREADY_EXISTS: u32 = 1410;

const WS_POPUP: u32 = 0x8000_0000;
const WS_EX_TOPMOST: u32 = 0x0000_0008;
const WS_EX_TRANSPARENT: u32 = 0x0000_0020;
const WS_EX_TOOLWINDOW: u32 = 0x0000_0080;
const WS_EX_APPWINDOW: u32 = 0x0004_0000;
const WS_EX_LAYERED: u32 = 0x0008_0000;
const WS_EX_NOACTIVATE: u32 = 0x0800_0000;

const SWP_NOSIZE: u32 = 0x0001;
const SWP_NOMOVE: u32 = 0x0002;
const SWP_NOZORDER: u32 = 0x0004;
const SWP_NOACTIVATE: u32 = 0x0010;
const SWP_FRAMECHANGED: u32 = 0x0020;
const SWP_SHOWWINDOW: u32 = 0x0040;
const SWP_NOOWNERZORDER: u32 = 0x0200;
const HWND_TOPMOST: Hwnd = -1isize as Hwnd;
const GWL_EXSTYLE: i32 = -20;
const GW_HWNDPREV: u32 = 3;

const S_OK: i32 = 0;
const QUNS_BUSY: i32 = 2;
const QUNS_RUNNING_D3D_FULL_SCREEN: i32 = 3;
const QUNS_PRESENTATION_MODE: i32 = 4;

const WM_MOUSEACTIVATE: u32 = 0x0021;
const WM_NCHITTEST: u32 = 0x0084;
const MA_NOACTIVATE: isize = 3;
const HTTRANSPARENT: isize = -1;
const IDC_HAND: *const u16 = 32649usize as *const u16;

const TRANSPARENT_BK: i32 = 1;
const FW_MEDIUM: i32 = 500;
const DEFAULT_CHARSET: u32 = 1;
const OUT_DEFAULT_PRECIS: u32 = 0;
const CLIP_DEFAULT_PRECIS: u32 = 0;
const ANTIALIASED_QUALITY: u32 = 3;
const DEFAULT_PITCH: u32 = 0;

const DT_CENTER: u32 = 0x0000_0001;
const DT_VCENTER: u32 = 0x0000_0004;
const DT_SINGLELINE: u32 = 0x0000_0020;
const DT_CALCRECT: u32 = 0x0000_0400;
const DT_NOPREFIX: u32 = 0x0000_0800;
const DT_END_ELLIPSIS: u32 = 0x0000_8000;

const BI_RGB: u32 = 0;
const DIB_RGB_COLORS: u32 = 0;
const AC_SRC_OVER: u8 = 0x00;
const AC_SRC_ALPHA: u8 = 0x01;
const ULW_ALPHA: u32 = 0x0000_0002;
const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
const DWMWCP_ROUND: u32 = 2;

const DOCK_HANDLE_CLASS_NAME: &str = "DayNoteDockHandleWindow";
const NATIVE_TOOLTIP_CLASS_NAME: &str = "DayNoteNativeTooltipWindow";

const fn rgb_colorref(r: u8, g: u8, b: u8) -> u32 {
    (r as u32) | ((g as u32) << 8) | ((b as u32) << 16)
}

#[repr(C)]
struct Rect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

#[repr(C)]
struct WndClassExW {
    cb_size: u32,
    style: u32,
    lpfn_wnd_proc: Option<WndProc>,
    cb_cls_extra: i32,
    cb_wnd_extra: i32,
    h_instance: Hinstance,
    h_icon: Hicon,
    h_cursor: Hcursor,
    hbr_background: Hbrush,
    lpsz_menu_name: *const u16,
    lpsz_class_name: *const u16,
    h_icon_sm: Hicon,
}

#[repr(C)]
struct Point {
    x: i32,
    y: i32,
}

#[repr(C)]
struct Size {
    cx: i32,
    cy: i32,
}

#[repr(C)]
struct BlendFunction {
    blend_op: u8,
    blend_flags: u8,
    source_constant_alpha: u8,
    alpha_format: u8,
}

#[repr(C)]
struct BitmapInfoHeader {
    bi_size: u32,
    bi_width: i32,
    bi_height: i32,
    bi_planes: u16,
    bi_bit_count: u16,
    bi_compression: u32,
    bi_size_image: u32,
    bi_x_pels_per_meter: i32,
    bi_y_pels_per_meter: i32,
    bi_clr_used: u32,
    bi_clr_important: u32,
}

#[repr(C)]
struct RgbQuad {
    rgb_blue: u8,
    rgb_green: u8,
    rgb_red: u8,
    rgb_reserved: u8,
}

#[repr(C)]
struct BitmapInfo {
    bmi_header: BitmapInfoHeader,
    bmi_colors: [RgbQuad; 1],
}

#[repr(C)]
struct OsVersionInfoW {
    dw_os_version_info_size: u32,
    dw_major_version: u32,
    dw_minor_version: u32,
    dw_build_number: u32,
    dw_platform_id: u32,
    sz_csd_version: [u16; 128],
}

#[link(name = "user32")]
extern "system" {
    fn GetAsyncKeyState(vkey: i32) -> i16;
    fn MessageBoxW(hwnd: Hwnd, lp_text: *const u16, lp_caption: *const u16, u_type: u32) -> i32;
    fn ShowWindow(hwnd: Hwnd, n_cmd_show: i32) -> i32;
    fn RegisterClassExW(lpwcx: *const WndClassExW) -> u16;
    fn CreateWindowExW(
        dw_ex_style: u32,
        lp_class_name: *const u16,
        lp_window_name: *const u16,
        dw_style: u32,
        x: i32,
        y: i32,
        n_width: i32,
        n_height: i32,
        h_wnd_parent: Hwnd,
        h_menu: Hmenu,
        h_instance: Hinstance,
        lp_param: *mut core::ffi::c_void,
    ) -> Hwnd;
    fn DestroyWindow(hwnd: Hwnd) -> i32;
    fn DefWindowProcW(hwnd: Hwnd, msg: u32, w_param: usize, l_param: isize) -> isize;
    fn LoadCursorW(h_instance: Hinstance, lp_cursor_name: *const u16) -> Hcursor;
    fn GetDC(hwnd: Hwnd) -> Hdc;
    fn ReleaseDC(hwnd: Hwnd, hdc: Hdc) -> i32;
    fn UpdateLayeredWindow(
        hwnd: Hwnd,
        hdc_dst: Hdc,
        ppt_dst: *const Point,
        psize: *const Size,
        hdc_src: Hdc,
        ppt_src: *const Point,
        cr_key: u32,
        pblend: *const BlendFunction,
        dw_flags: u32,
    ) -> i32;
    fn SetWindowPos(
        hwnd: Hwnd,
        hwnd_insert_after: Hwnd,
        x: i32,
        y: i32,
        cx: i32,
        cy: i32,
        u_flags: u32,
    ) -> i32;
    fn IsWindow(hwnd: Hwnd) -> i32;
    fn IsWindowVisible(hwnd: Hwnd) -> i32;
    fn GetWindow(hwnd: Hwnd, u_cmd: u32) -> Hwnd;
    #[cfg(target_pointer_width = "64")]
    fn GetWindowLongPtrW(hwnd: Hwnd, n_index: i32) -> isize;
    #[cfg(target_pointer_width = "64")]
    fn SetWindowLongPtrW(hwnd: Hwnd, n_index: i32, dw_new_long: isize) -> isize;
    #[cfg(not(target_pointer_width = "64"))]
    fn GetWindowLongW(hwnd: Hwnd, n_index: i32) -> i32;
    #[cfg(not(target_pointer_width = "64"))]
    fn SetWindowLongW(hwnd: Hwnd, n_index: i32, dw_new_long: i32) -> i32;
    fn DrawTextW(
        hdc: Hdc,
        lpch_text: *const u16,
        cch_text: i32,
        lprc: *mut Rect,
        format: u32,
    ) -> i32;
}

#[link(name = "dwmapi")]
extern "system" {
    fn DwmSetWindowAttribute(
        hwnd: Hwnd,
        dw_attribute: u32,
        pv_attribute: *const core::ffi::c_void,
        cb_attribute: u32,
    ) -> i32;
}

#[link(name = "gdi32")]
extern "system" {
    fn CreateCompatibleDC(hdc: Hdc) -> Hdc;
    fn DeleteDC(hdc: Hdc) -> i32;
    fn CreateDIBSection(
        hdc: Hdc,
        pbmi: *const BitmapInfo,
        usage: u32,
        ppv_bits: *mut *mut core::ffi::c_void,
        h_section: *mut core::ffi::c_void,
        offset: u32,
    ) -> Hbitmap;
    fn CreateFontW(
        c_height: i32,
        c_width: i32,
        c_escapement: i32,
        c_orientation: i32,
        c_weight: i32,
        b_italic: u32,
        b_underline: u32,
        b_strike_out: u32,
        i_char_set: u32,
        i_out_precision: u32,
        i_clip_precision: u32,
        i_quality: u32,
        i_pitch_and_family: u32,
        psz_face_name: *const u16,
    ) -> Hfont;
    fn SetBkMode(hdc: Hdc, mode: i32) -> i32;
    fn SetTextColor(hdc: Hdc, color: u32) -> u32;
    fn GdiFlush() -> i32;
    fn SelectObject(hdc: Hdc, h: Hgdiobj) -> Hgdiobj;
    fn DeleteObject(ho: Hgdiobj) -> i32;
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
    fn SHQueryUserNotificationState(pquns: *mut i32) -> i32;
    fn SHChangeNotify(w_event_id: i32, u_flags: u32, dw_item1: *const core::ffi::c_void, dw_item2: *const core::ffi::c_void);
}

#[link(name = "advapi32")]
extern "system" {
    fn RegCreateKeyExW(
        h_key: isize,
        lp_sub_key: *const u16,
        reserved: u32,
        lp_class: *mut u16,
        dw_options: u32,
        sam_desired: u32,
        lp_security_attributes: *const core::ffi::c_void,
        phk_result: *mut isize,
        lpdw_disposition: *mut u32,
    ) -> i32;
    fn RegOpenKeyExW(
        h_key: isize,
        lp_sub_key: *const u16,
        ul_options: u32,
        sam_desired: u32,
        phk_result: *mut isize,
    ) -> i32;
    fn RegQueryValueExW(
        h_key: isize,
        lp_value_name: *const u16,
        lp_reserved: *mut u32,
        lp_type: *mut u32,
        lp_data: *mut u8,
        lpcb_data: *mut u32,
    ) -> i32;
    fn RegSetValueExW(
        h_key: isize,
        lp_value_name: *const u16,
        reserved: u32,
        dw_type: u32,
        lp_data: *const u8,
        cb_data: u32,
    ) -> i32;
    fn RegCloseKey(h_key: isize) -> i32;
}

#[link(name = "shlwapi")]
extern "system" {
    fn AssocQueryStringW(
        flags: u32,
        str_type: u32,
        psz_assoc: *const u16,
        psz_extra: *const u16,
        psz_out: *mut u16,
        pcch_out: *mut u32,
    ) -> i32;
}

#[link(name = "kernel32")]
extern "system" {
    fn GetModuleHandleW(lp_module_name: *const u16) -> Hinstance;
    fn GetLastError() -> u32;
    fn GetUserDefaultUILanguage() -> u16;
    fn GetCurrentPackageFullName(
        package_full_name_length: *mut u32,
        package_full_name: *mut u16,
    ) -> i32;
    fn GetCurrentApplicationUserModelId(
        application_user_model_id_length: *mut u32,
        application_user_model_id: *mut u16,
    ) -> i32;
    fn ReplaceFileW(
        lp_replaced_file_name: *const u16,
        lp_replacement_file_name: *const u16,
        lp_backup_file_name: *const u16,
        dw_replace_flags: u32,
        lp_exclude: *mut std::ffi::c_void,
        lp_reserved: *mut std::ffi::c_void,
    ) -> i32;
    fn MoveFileExW(
        lp_existing_file_name: *const u16,
        lp_new_file_name: *const u16,
        dw_flags: u32,
    ) -> i32;
    fn GetFileAttributesW(lp_file_name: *const u16) -> u32;
    fn SetFileAttributesW(lp_file_name: *const u16, dw_file_attributes: u32) -> i32;
}

#[link(name = "ntdll")]
extern "system" {
    fn RtlGetVersion(lp_version_information: *mut OsVersionInfoW) -> i32;
}

#[derive(Default)]
struct NativeTooltipState {
    hwnd: isize,
    owner_label: Option<String>,
    active_tooltip_id: Option<String>,
    gen: u64,
    app_handle: Option<AppHandle>,
}

static DOCK_HANDLES: OnceLock<Mutex<HashMap<String, isize>>> = OnceLock::new();
static DOCK_HANDLE_CLASS_REGISTERED: AtomicBool = AtomicBool::new(false);
static NATIVE_TOOLTIP_STATE: OnceLock<Mutex<NativeTooltipState>> = OnceLock::new();
static NATIVE_TOOLTIP_CLASS_REGISTERED: AtomicBool = AtomicBool::new(false);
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

fn dock_handles_map() -> &'static Mutex<HashMap<String, isize>> {
    DOCK_HANDLES.get_or_init(|| Mutex::new(HashMap::new()))
}

unsafe extern "system" fn dock_handle_wnd_proc(
    hwnd: Hwnd,
    msg: u32,
    w_param: usize,
    l_param: isize,
) -> isize {
    if msg == WM_MOUSEACTIVATE {
        return MA_NOACTIVATE;
    }
    DefWindowProcW(hwnd, msg, w_param, l_param)
}

unsafe fn ensure_dock_handle_class_registered(h_instance: Hinstance) -> bool {
    if DOCK_HANDLE_CLASS_REGISTERED.load(Ordering::Acquire) {
        return true;
    }
    let class_name = to_wide_null(DOCK_HANDLE_CLASS_NAME);
    let wc = WndClassExW {
        cb_size: std::mem::size_of::<WndClassExW>() as u32,
        style: 0,
        lpfn_wnd_proc: Some(dock_handle_wnd_proc),
        cb_cls_extra: 0,
        cb_wnd_extra: 0,
        h_instance,
        h_icon: ptr::null_mut(),
        h_cursor: LoadCursorW(ptr::null_mut(), IDC_HAND),
        hbr_background: ptr::null_mut(),
        lpsz_menu_name: ptr::null(),
        lpsz_class_name: class_name.as_ptr(),
        h_icon_sm: ptr::null_mut(),
    };
    let atom = RegisterClassExW(&wc);
    if atom != 0 || GetLastError() == ERROR_CLASS_ALREADY_EXISTS {
        DOCK_HANDLE_CLASS_REGISTERED.store(true, Ordering::Release);
        true
    } else {
        false
    }
}

unsafe fn paint_layered_handle(hwnd: Hwnd, visual: &DockHandleVisual, pixels: &[u8]) {
    let width = visual.width.max(1);
    let height = visual.height.max(1);

    let screen_dc = GetDC(ptr::null_mut());
    if screen_dc.is_null() {
        return;
    }
    let mem_dc = CreateCompatibleDC(screen_dc);
    if mem_dc.is_null() {
        ReleaseDC(ptr::null_mut(), screen_dc);
        return;
    }

    let bmi = BitmapInfo {
        bmi_header: BitmapInfoHeader {
            bi_size: std::mem::size_of::<BitmapInfoHeader>() as u32,
            bi_width: width,
            bi_height: -height,
            bi_planes: 1,
            bi_bit_count: 32,
            bi_compression: BI_RGB,
            bi_size_image: 0,
            bi_x_pels_per_meter: 0,
            bi_y_pels_per_meter: 0,
            bi_clr_used: 0,
            bi_clr_important: 0,
        },
        bmi_colors: [RgbQuad {
            rgb_blue: 0,
            rgb_green: 0,
            rgb_red: 0,
            rgb_reserved: 0,
        }],
    };

    let mut bits_ptr: *mut core::ffi::c_void = ptr::null_mut();
    let hbmp = CreateDIBSection(
        mem_dc,
        &bmi,
        DIB_RGB_COLORS,
        &mut bits_ptr,
        ptr::null_mut(),
        0,
    );

    if !hbmp.is_null() && !bits_ptr.is_null() {
        ptr::copy_nonoverlapping(pixels.as_ptr(), bits_ptr as *mut u8, pixels.len());
        let old_obj = SelectObject(mem_dc, hbmp);

        let dst_pt = Point {
            x: visual.x,
            y: visual.y,
        };
        let size = Size {
            cx: width,
            cy: height,
        };
        let src_pt = Point { x: 0, y: 0 };
        let blend = BlendFunction {
            blend_op: AC_SRC_OVER,
            blend_flags: 0,
            source_constant_alpha: 255,
            alpha_format: AC_SRC_ALPHA,
        };

        UpdateLayeredWindow(
            hwnd,
            screen_dc,
            &dst_pt,
            &size,
            mem_dc,
            &src_pt,
            0,
            &blend,
            ULW_ALPHA,
        );
        ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            visual.x,
            visual.y,
            width,
            height,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );

        if !old_obj.is_null() {
            SelectObject(mem_dc, old_obj);
        }
    }

    if !hbmp.is_null() {
        DeleteObject(hbmp);
    }
    DeleteDC(mem_dc);
    ReleaseDC(ptr::null_mut(), screen_dc);
}

fn to_wide_null(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(Some(0)).collect()
}

fn path_to_wide_null(path: &Path) -> Vec<u16> {
    path.as_os_str().encode_wide().chain(Some(0)).collect()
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

pub fn show_or_update_dock_handle(app: &AppHandle, key: &str, visual: DockHandleVisual) {
    let key_owned = key.to_string();
    let pixels = render_dock_handle_bgra(&visual);
    let _ = app.run_on_main_thread(move || unsafe {
        let h_instance = GetModuleHandleW(ptr::null());
        if !ensure_dock_handle_class_registered(h_instance) {
            return;
        }

        let width = visual.width.max(1);
        let height = visual.height.max(1);
        let mut hwnd = dock_handles_map()
            .lock()
            .ok()
            .and_then(|mut map| {
                let raw = *map.get(&key_owned)?;
                let candidate = raw as Hwnd;
                if !candidate.is_null() && IsWindow(candidate) != 0 {
                    Some(candidate)
                } else {
                    map.remove(&key_owned);
                    None
                }
            })
            .unwrap_or(ptr::null_mut());

        if hwnd.is_null() {
            let class_name = to_wide_null(DOCK_HANDLE_CLASS_NAME);
            let ex_style =
                WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE;
            hwnd = CreateWindowExW(
                ex_style,
                class_name.as_ptr(),
                ptr::null(),
                WS_POPUP,
                visual.x,
                visual.y,
                width,
                height,
                ptr::null_mut(),
                ptr::null_mut(),
                h_instance,
                ptr::null_mut(),
            );
            if hwnd.is_null() {
                return;
            }
            if let Ok(mut map) = dock_handles_map().lock() {
                map.insert(key_owned, hwnd as isize);
            }
        }

        paint_layered_handle(hwnd, &visual, &pixels);
    });
}

pub fn remove_dock_handle(app: &AppHandle, key: &str) {
    let key_owned = key.to_string();
    let _ = app.run_on_main_thread(move || unsafe {
        let removed = dock_handles_map()
            .lock()
            .ok()
            .and_then(|mut map| map.remove(&key_owned));
        if let Some(raw) = removed {
            let hwnd = raw as Hwnd;
            if !hwnd.is_null() && IsWindow(hwnd) != 0 {
                DestroyWindow(hwnd);
            }
        }
    });
}

pub fn clear_all_dock_handles(app: &AppHandle) {
    let _ = app.run_on_main_thread(move || unsafe {
        let handles: Vec<isize> = dock_handles_map()
            .lock()
            .ok()
            .map(|mut map| map.drain().map(|(_, raw)| raw).collect())
            .unwrap_or_default();
        for raw in handles {
            let hwnd = raw as Hwnd;
            if !hwnd.is_null() && IsWindow(hwnd) != 0 {
                DestroyWindow(hwnd);
            }
        }
    });
}

fn native_tooltip_state() -> &'static Mutex<NativeTooltipState> {
    NATIVE_TOOLTIP_STATE.get_or_init(|| Mutex::new(NativeTooltipState::default()))
}

fn is_tooltip_gen_current(expected_gen: u64) -> bool {
    native_tooltip_state()
        .lock()
        .map(|state| state.gen == expected_gen)
        .unwrap_or(false)
}

unsafe extern "system" fn native_tooltip_wnd_proc(
    hwnd: Hwnd,
    msg: u32,
    w_param: usize,
    l_param: isize,
) -> isize {
    if msg == WM_NCHITTEST {
        return HTTRANSPARENT;
    }
    if msg == WM_MOUSEACTIVATE {
        return MA_NOACTIVATE;
    }
    DefWindowProcW(hwnd, msg, w_param, l_param)
}

unsafe fn ensure_native_tooltip_class_registered(h_instance: Hinstance) -> bool {
    if NATIVE_TOOLTIP_CLASS_REGISTERED.load(Ordering::Acquire) {
        return true;
    }
    let class_name = to_wide_null(NATIVE_TOOLTIP_CLASS_NAME);
    let wc = WndClassExW {
        cb_size: std::mem::size_of::<WndClassExW>() as u32,
        style: 0,
        lpfn_wnd_proc: Some(native_tooltip_wnd_proc),
        cb_cls_extra: 0,
        cb_wnd_extra: 0,
        h_instance,
        h_icon: ptr::null_mut(),
        h_cursor: ptr::null_mut(),
        hbr_background: ptr::null_mut(),
        lpsz_menu_name: ptr::null(),
        lpsz_class_name: class_name.as_ptr(),
        h_icon_sm: ptr::null_mut(),
    };
    let atom = RegisterClassExW(&wc);
    if atom != 0 || GetLastError() == ERROR_CLASS_ALREADY_EXISTS {
        NATIVE_TOOLTIP_CLASS_REGISTERED.store(true, Ordering::Release);
        true
    } else {
        false
    }
}

unsafe fn create_tooltip_font(neg_height_px: i32, face_name: &str) -> Hfont {
    let face_wide = to_wide_null(face_name);
    CreateFontW(
        neg_height_px,
        0,
        0,
        0,
        FW_MEDIUM,
        0,
        0,
        0,
        DEFAULT_CHARSET,
        OUT_DEFAULT_PRECIS,
        CLIP_DEFAULT_PRECIS,
        ANTIALIASED_QUALITY,
        DEFAULT_PITCH,
        face_wide.as_ptr(),
    )
}

unsafe fn paint_native_tooltip(hwnd: Hwnd, visual: &NativeTooltipVisual, expected_gen: u64) {
    let scale = if visual.scale.is_finite() && visual.scale > 0.1 {
        visual.scale
    } else {
        1.0
    };

    let screen_dc = GetDC(ptr::null_mut());
    if screen_dc.is_null() {
        return;
    }
    let mem_dc = CreateCompatibleDC(screen_dc);
    if mem_dc.is_null() {
        ReleaseDC(ptr::null_mut(), screen_dc);
        return;
    }

    let body_font_px = (11.0 * scale).round().max(10.0) as i32;
    let shortcut_font_px = (10.0 * scale).round().max(9.0) as i32;
    let body_font_name = if visual.content.is_ascii() {
        "Segoe UI"
    } else {
        "Microsoft YaHei UI"
    };
    let body_font = create_tooltip_font(-body_font_px, body_font_name);
    let shortcut_text = visual
        .shortcut
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let shortcut_font = if shortcut_text.is_some() {
        create_tooltip_font(-shortcut_font_px, "Consolas")
    } else {
        ptr::null_mut()
    };

    let body_wide = to_wide_null(&visual.content);
    let shortcut_wide = shortcut_text.map(to_wide_null);

    // Measure text extents before allocating the exact DIB size.
    let mut body_rc = Rect {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    let old_measure_font = if !body_font.is_null() {
        SelectObject(mem_dc, body_font)
    } else {
        ptr::null_mut()
    };
    DrawTextW(
        mem_dc,
        body_wide.as_ptr(),
        -1,
        &mut body_rc,
        DT_CALCRECT | DT_SINGLELINE | DT_NOPREFIX,
    );
    let raw_body_w = (body_rc.right - body_rc.left).max(1) + 2;
    let body_h = (body_rc.bottom - body_rc.top).max(body_font_px);

    let (sc_text_w, sc_text_h) = if let Some(ref sc_wide) = shortcut_wide {
        if !shortcut_font.is_null() {
            SelectObject(mem_dc, shortcut_font);
        }
        let mut sc_rc = Rect {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        DrawTextW(
            mem_dc,
            sc_wide.as_ptr(),
            -1,
            &mut sc_rc,
            DT_CALCRECT | DT_SINGLELINE | DT_NOPREFIX,
        );
        (
            (sc_rc.right - sc_rc.left).max(1) + 2,
            (sc_rc.bottom - sc_rc.top).max(shortcut_font_px),
        )
    } else {
        (0, 0)
    };
    if !old_measure_font.is_null() {
        SelectObject(mem_dc, old_measure_font);
    }

    let pad_x = (10.0 * scale).round().max(6.0) as i32;
    let pad_y = (5.0 * scale).round().max(3.0) as i32;
    let max_total_w = (230.0 * scale).round().max(120.0) as i32;
    let badge_gap = (6.0 * scale).round().max(4.0) as i32;
    let badge_pad_x = (5.0 * scale).round().max(3.0) as i32;
    let badge_pad_y = (2.0 * scale).round().max(1.0) as i32;

    let (badge_w, badge_h, reserved_right) = if shortcut_wide.is_some() {
        let bw = (sc_text_w + badge_pad_x * 2).min(max_total_w / 2);
        let bh = sc_text_h + badge_pad_y * 2;
        (bw, bh, badge_gap + bw)
    } else {
        (0, 0, 0)
    };

    let max_content_w = (max_total_w - pad_x * 2 - reserved_right)
        .max((32.0 * scale).round() as i32);
    let content_w = raw_body_w.min(max_content_w);
    let tip_w = (pad_x * 2 + content_w + reserved_right)
        .min(max_total_w)
        .max(24);
    let tip_h = (pad_y * 2 + body_h.max(badge_h)).max((24.0 * scale).round() as i32);

    let badge_rect = if shortcut_wide.is_some() {
        Some(TooltipBadgeRect {
            x: pad_x + content_w + badge_gap,
            y: (tip_h - badge_h) / 2,
            width: badge_w,
            height: badge_h,
            radius: 4.0 * scale,
        })
    } else {
        None
    };

    let (x, y) = compute_native_tooltip_position(
        visual.anchor_x_phys,
        visual.anchor_w_phys,
        visual.win_top_phys,
        visual.win_bottom_phys,
        tip_w,
        tip_h,
        visual.work_x,
        visual.work_y,
        visual.work_width,
        visual.work_height,
        scale,
        visual.align,
        visual.preferred_side,
    );

    let (bg_pixels, alpha_mask) =
        render_native_tooltip_background(tip_w as usize, tip_h as usize, 8.0 * scale, badge_rect);

    let bmi = BitmapInfo {
        bmi_header: BitmapInfoHeader {
            bi_size: std::mem::size_of::<BitmapInfoHeader>() as u32,
            bi_width: tip_w,
            bi_height: -tip_h,
            bi_planes: 1,
            bi_bit_count: 32,
            bi_compression: BI_RGB,
            bi_size_image: 0,
            bi_x_pels_per_meter: 0,
            bi_y_pels_per_meter: 0,
            bi_clr_used: 0,
            bi_clr_important: 0,
        },
        bmi_colors: [RgbQuad {
            rgb_blue: 0,
            rgb_green: 0,
            rgb_red: 0,
            rgb_reserved: 0,
        }],
    };

    let mut bits_ptr: *mut core::ffi::c_void = ptr::null_mut();
    let hbmp = CreateDIBSection(
        mem_dc,
        &bmi,
        DIB_RGB_COLORS,
        &mut bits_ptr,
        ptr::null_mut(),
        0,
    );

    if !hbmp.is_null() && !bits_ptr.is_null() {
        ptr::copy_nonoverlapping(bg_pixels.as_ptr(), bits_ptr as *mut u8, bg_pixels.len());
        let old_bmp = SelectObject(mem_dc, hbmp);
        SetBkMode(mem_dc, TRANSPARENT_BK);

        let old_draw_font = if !body_font.is_null() {
            SelectObject(mem_dc, body_font)
        } else {
            ptr::null_mut()
        };
        SetTextColor(mem_dc, rgb_colorref(0xFB, 0xF7, 0xEC));
        let mut body_draw_rc = Rect {
            left: pad_x,
            top: pad_y,
            right: pad_x + content_w,
            bottom: tip_h - pad_y,
        };
        DrawTextW(
            mem_dc,
            body_wide.as_ptr(),
            -1,
            &mut body_draw_rc,
            DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | DT_NOPREFIX,
        );

        if let (Some(ref sc_wide), Some(b)) = (shortcut_wide, badge_rect) {
            if !shortcut_font.is_null() {
                SelectObject(mem_dc, shortcut_font);
            }
            SetTextColor(mem_dc, rgb_colorref(0xF6, 0xE8, 0xB8));
            let mut sc_draw_rc = Rect {
                left: b.x,
                top: b.y,
                right: b.x + b.width,
                bottom: b.y + b.height,
            };
            DrawTextW(
                mem_dc,
                sc_wide.as_ptr(),
                -1,
                &mut sc_draw_rc,
                DT_SINGLELINE | DT_VCENTER | DT_CENTER | DT_END_ELLIPSIS | DT_NOPREFIX,
            );
        }

        if !old_draw_font.is_null() {
            SelectObject(mem_dc, old_draw_font);
        }
        GdiFlush();

        let dib_slice = std::slice::from_raw_parts_mut(bits_ptr as *mut u8, bg_pixels.len());
        apply_alpha_mask_and_premultiply(dib_slice, &alpha_mask);

        if is_tooltip_gen_current(expected_gen) {
            let dst_pt = Point { x, y };
            let size = Size {
                cx: tip_w,
                cy: tip_h,
            };
            let src_pt = Point { x: 0, y: 0 };
            let blend = BlendFunction {
                blend_op: AC_SRC_OVER,
                blend_flags: 0,
                source_constant_alpha: 255,
                alpha_format: AC_SRC_ALPHA,
            };

            UpdateLayeredWindow(
                hwnd,
                screen_dc,
                &dst_pt,
                &size,
                mem_dc,
                &src_pt,
                0,
                &blend,
                ULW_ALPHA,
            );
            SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                x,
                y,
                tip_w,
                tip_h,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }

        if !old_bmp.is_null() {
            SelectObject(mem_dc, old_bmp);
        }
    }

    if !hbmp.is_null() {
        DeleteObject(hbmp);
    }
    if !body_font.is_null() {
        DeleteObject(body_font);
    }
    if !shortcut_font.is_null() {
        DeleteObject(shortcut_font);
    }
    DeleteDC(mem_dc);
    ReleaseDC(ptr::null_mut(), screen_dc);
}

pub fn show_native_tooltip(
    app: &AppHandle,
    visual: NativeTooltipVisual,
) -> Result<bool, String> {
    let my_gen = {
        let mut state = native_tooltip_state()
            .lock()
            .map_err(|e| e.to_string())?;
        state.gen = state.gen.wrapping_add(1);
        state.owner_label = Some(visual.owner_label.clone());
        state.active_tooltip_id = Some(visual.tooltip_id.clone());
        state.app_handle = Some(app.clone());
        state.gen
    };

    let _ = app.run_on_main_thread(move || unsafe {
        if !is_tooltip_gen_current(my_gen) {
            return;
        }
        let h_instance = GetModuleHandleW(ptr::null());
        if !ensure_native_tooltip_class_registered(h_instance) {
            return;
        }

        let mut hwnd = native_tooltip_state()
            .lock()
            .ok()
            .and_then(|mut state| {
                if state.hwnd != 0 {
                    let candidate = state.hwnd as Hwnd;
                    if !candidate.is_null() && IsWindow(candidate) != 0 {
                        return Some(candidate);
                    }
                    state.hwnd = 0;
                }
                None
            })
            .unwrap_or(ptr::null_mut());

        if hwnd.is_null() {
            let class_name = to_wide_null(NATIVE_TOOLTIP_CLASS_NAME);
            let ex_style = WS_EX_LAYERED
                | WS_EX_TOOLWINDOW
                | WS_EX_TOPMOST
                | WS_EX_NOACTIVATE
                | WS_EX_TRANSPARENT;
            hwnd = CreateWindowExW(
                ex_style,
                class_name.as_ptr(),
                ptr::null(),
                WS_POPUP,
                0,
                0,
                1,
                1,
                ptr::null_mut(),
                ptr::null_mut(),
                h_instance,
                ptr::null_mut(),
            );
            if hwnd.is_null() {
                return;
            }
            if let Ok(mut state) = native_tooltip_state().lock() {
                state.hwnd = hwnd as isize;
            }
        }

        if !is_tooltip_gen_current(my_gen) {
            ShowWindow(hwnd, SW_HIDE);
            return;
        }

        paint_native_tooltip(hwnd, &visual, my_gen);
    });

    Ok(true)
}

fn schedule_hide_native_tooltip(
    app_opt: Option<AppHandle>,
    raw_hwnd: isize,
    expected_gen: u64,
) {
    if raw_hwnd == 0 {
        return;
    }
    if let Some(app) = app_opt {
        let _ = app.run_on_main_thread(move || unsafe {
            if !is_tooltip_gen_current(expected_gen) {
                return;
            }
            let hwnd = raw_hwnd as Hwnd;
            if !hwnd.is_null() && IsWindow(hwnd) != 0 {
                ShowWindow(hwnd, SW_HIDE);
            }
        });
    }
}

pub fn hide_native_tooltip(app: &AppHandle, owner_label: &str, tooltip_id: Option<&str>) {
    let hide_job = native_tooltip_state().lock().ok().and_then(|mut state| {
        if state.owner_label.as_deref() != Some(owner_label) {
            return None;
        }
        if let Some(id) = tooltip_id {
            if state.active_tooltip_id.as_deref() != Some(id) {
                return None;
            }
        }
        state.gen = state.gen.wrapping_add(1);
        state.owner_label = None;
        state.active_tooltip_id = None;
        Some((state.hwnd, state.gen))
    });

    if let Some((raw_hwnd, my_gen)) = hide_job {
        schedule_hide_native_tooltip(Some(app.clone()), raw_hwnd, my_gen);
    }
}

pub fn hide_native_tooltip_for_owner(owner_label: &str) {
    let hide_job = native_tooltip_state().lock().ok().and_then(|mut state| {
        if state.owner_label.as_deref() != Some(owner_label) {
            return None;
        }
        state.gen = state.gen.wrapping_add(1);
        state.owner_label = None;
        state.active_tooltip_id = None;
        Some((state.app_handle.clone(), state.hwnd, state.gen))
    });

    if let Some((app_opt, raw_hwnd, my_gen)) = hide_job {
        schedule_hide_native_tooltip(app_opt, raw_hwnd, my_gen);
    }
}

pub fn destroy_native_tooltip() {
    let raw_hwnd = native_tooltip_state()
        .lock()
        .ok()
        .map(|mut state| {
            state.gen = state.gen.wrapping_add(1);
            state.owner_label = None;
            state.active_tooltip_id = None;
            state.app_handle = None;
            let raw = state.hwnd;
            state.hwnd = 0;
            raw
        })
        .unwrap_or(0);

    if raw_hwnd != 0 {
        unsafe {
            let hwnd = raw_hwnd as Hwnd;
            if !hwnd.is_null() && IsWindow(hwnd) != 0 {
                DestroyWindow(hwnd);
            }
        }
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

unsafe fn ensure_hwnd_topmost_no_activate(hwnd: Hwnd) -> bool {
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

pub fn ensure_dock_handle_topmost(app: &AppHandle, key: &str) {
    let key = key.to_string();
    let _ = app.run_on_main_thread(move || {
        let raw_hwnd = dock_handles_map()
            .lock()
            .ok()
            .and_then(|map| map.get(&key).copied());
        if let Some(raw) = raw_hwnd {
            unsafe {
                let hwnd = raw as Hwnd;
                if !hwnd.is_null() && IsWindow(hwnd) != 0 {
                    let _ = ensure_hwnd_topmost_no_activate(hwnd);
                }
            }
        }
    });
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

fn current_application_user_model_id() -> Option<String> {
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

pub fn detect_system_language_is_chinese() -> bool {
    // Primary language ID for Chinese (LANG_CHINESE) is 0x04.
    let lang_id = unsafe { GetUserDefaultUILanguage() };
    (lang_id & 0x03ff) == 0x04
}
