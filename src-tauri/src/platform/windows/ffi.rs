use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;

pub(super) type Hwnd = *mut core::ffi::c_void;
pub(super) type Hinstance = *mut core::ffi::c_void;
pub(super) type Hicon = *mut core::ffi::c_void;
pub(super) type Hcursor = *mut core::ffi::c_void;
pub(super) type Hbrush = *mut core::ffi::c_void;
pub(super) type Hmenu = *mut core::ffi::c_void;
pub(super) type Hdc = *mut core::ffi::c_void;
pub(super) type Hbitmap = *mut core::ffi::c_void;
pub(super) type Hfont = *mut core::ffi::c_void;
pub(super) type Hgdiobj = *mut core::ffi::c_void;
pub(super) type WndProc = unsafe extern "system" fn(Hwnd, u32, usize, isize) -> isize;

pub(super) const VK_LBUTTON: i32 = 0x01;
pub(super) const VK_SHIFT: i32 = 0x10;
pub(super) const MB_OK: u32 = 0x0000_0000;
pub(super) const MB_ICONERROR: u32 = 0x0000_0010;
pub(super) const SW_HIDE: i32 = 0;
pub(super) const SW_SHOWNORMAL: i32 = 1;
pub(super) const SW_SHOWNOACTIVATE: i32 = 4;
pub(super) const ERROR_SUCCESS: i32 = 0;
pub(super) const ERROR_INSUFFICIENT_BUFFER: i32 = 122;
pub(super) const ERROR_CLASS_ALREADY_EXISTS: u32 = 1410;

pub(super) const WS_POPUP: u32 = 0x8000_0000;
pub(super) const WS_EX_TOPMOST: u32 = 0x0000_0008;
pub(super) const WS_EX_TRANSPARENT: u32 = 0x0000_0020;
pub(super) const WS_EX_TOOLWINDOW: u32 = 0x0000_0080;
pub(super) const WS_EX_APPWINDOW: u32 = 0x0004_0000;
pub(super) const WS_EX_LAYERED: u32 = 0x0008_0000;
pub(super) const WS_EX_NOACTIVATE: u32 = 0x0800_0000;

pub(super) const SWP_NOSIZE: u32 = 0x0001;
pub(super) const SWP_NOMOVE: u32 = 0x0002;
pub(super) const SWP_NOZORDER: u32 = 0x0004;
pub(super) const SWP_NOACTIVATE: u32 = 0x0010;
pub(super) const SWP_FRAMECHANGED: u32 = 0x0020;
pub(super) const SWP_SHOWWINDOW: u32 = 0x0040;
pub(super) const SWP_NOOWNERZORDER: u32 = 0x0200;
pub(super) const HWND_TOPMOST: Hwnd = -1isize as Hwnd;
pub(super) const GWL_EXSTYLE: i32 = -20;
pub(super) const GW_HWNDPREV: u32 = 3;

pub(super) const S_OK: i32 = 0;
pub(super) const QUNS_BUSY: i32 = 2;
pub(super) const QUNS_RUNNING_D3D_FULL_SCREEN: i32 = 3;
pub(super) const QUNS_PRESENTATION_MODE: i32 = 4;

pub(super) const WM_MOUSEACTIVATE: u32 = 0x0021;
pub(super) const WM_NCHITTEST: u32 = 0x0084;
pub(super) const MA_NOACTIVATE: isize = 3;
pub(super) const HTTRANSPARENT: isize = -1;
pub(super) const IDC_HAND: *const u16 = 32649usize as *const u16;

pub(super) const TRANSPARENT_BK: i32 = 1;
pub(super) const FW_MEDIUM: i32 = 500;
pub(super) const DEFAULT_CHARSET: u32 = 1;
pub(super) const OUT_DEFAULT_PRECIS: u32 = 0;
pub(super) const CLIP_DEFAULT_PRECIS: u32 = 0;
pub(super) const ANTIALIASED_QUALITY: u32 = 3;
pub(super) const DEFAULT_PITCH: u32 = 0;

pub(super) const DT_CENTER: u32 = 0x0000_0001;
pub(super) const DT_VCENTER: u32 = 0x0000_0004;
pub(super) const DT_SINGLELINE: u32 = 0x0000_0020;
pub(super) const DT_CALCRECT: u32 = 0x0000_0400;
pub(super) const DT_NOPREFIX: u32 = 0x0000_0800;
pub(super) const DT_END_ELLIPSIS: u32 = 0x0000_8000;

pub(super) const BI_RGB: u32 = 0;
pub(super) const DIB_RGB_COLORS: u32 = 0;
pub(super) const AC_SRC_OVER: u8 = 0x00;
pub(super) const AC_SRC_ALPHA: u8 = 0x01;
pub(super) const ULW_ALPHA: u32 = 0x0000_0002;
pub(super) const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
pub(super) const DWMWCP_ROUND: u32 = 2;

pub(super) const DOCK_HANDLE_CLASS_NAME: &str = "DayNoteDockHandleWindow";
pub(super) const NATIVE_TOOLTIP_CLASS_NAME: &str = "DayNoteNativeTooltipWindow";

pub(super) const fn rgb_colorref(r: u8, g: u8, b: u8) -> u32 {
    (r as u32) | ((g as u32) << 8) | ((b as u32) << 16)
}

#[repr(C)]
pub(super) struct Rect {
    pub(super) left: i32,
    pub(super) top: i32,
    pub(super) right: i32,
    pub(super) bottom: i32,
}

#[repr(C)]
pub(super) struct WndClassExW {
    pub(super) cb_size: u32,
    pub(super) style: u32,
    pub(super) lpfn_wnd_proc: Option<WndProc>,
    pub(super) cb_cls_extra: i32,
    pub(super) cb_wnd_extra: i32,
    pub(super) h_instance: Hinstance,
    pub(super) h_icon: Hicon,
    pub(super) h_cursor: Hcursor,
    pub(super) hbr_background: Hbrush,
    pub(super) lpsz_menu_name: *const u16,
    pub(super) lpsz_class_name: *const u16,
    pub(super) h_icon_sm: Hicon,
}

#[repr(C)]
pub(super) struct Point {
    pub(super) x: i32,
    pub(super) y: i32,
}

#[repr(C)]
pub(super) struct Size {
    pub(super) cx: i32,
    pub(super) cy: i32,
}

#[repr(C)]
pub(super) struct BlendFunction {
    pub(super) blend_op: u8,
    pub(super) blend_flags: u8,
    pub(super) source_constant_alpha: u8,
    pub(super) alpha_format: u8,
}

#[repr(C)]
pub(super) struct BitmapInfoHeader {
    pub(super) bi_size: u32,
    pub(super) bi_width: i32,
    pub(super) bi_height: i32,
    pub(super) bi_planes: u16,
    pub(super) bi_bit_count: u16,
    pub(super) bi_compression: u32,
    pub(super) bi_size_image: u32,
    pub(super) bi_x_pels_per_meter: i32,
    pub(super) bi_y_pels_per_meter: i32,
    pub(super) bi_clr_used: u32,
    pub(super) bi_clr_important: u32,
}

#[repr(C)]
pub(super) struct RgbQuad {
    pub(super) rgb_blue: u8,
    pub(super) rgb_green: u8,
    pub(super) rgb_red: u8,
    pub(super) rgb_reserved: u8,
}

#[repr(C)]
pub(super) struct BitmapInfo {
    pub(super) bmi_header: BitmapInfoHeader,
    pub(super) bmi_colors: [RgbQuad; 1],
}

#[repr(C)]
pub(super) struct OsVersionInfoW {
    pub(super) dw_os_version_info_size: u32,
    pub(super) dw_major_version: u32,
    pub(super) dw_minor_version: u32,
    pub(super) dw_build_number: u32,
    pub(super) dw_platform_id: u32,
    pub(super) sz_csd_version: [u16; 128],
}

#[link(name = "user32")]
extern "system" {
    pub(super) fn GetAsyncKeyState(vkey: i32) -> i16;
    pub(super) fn MessageBoxW(hwnd: Hwnd, lp_text: *const u16, lp_caption: *const u16, u_type: u32) -> i32;
    pub(super) fn ShowWindow(hwnd: Hwnd, n_cmd_show: i32) -> i32;
    pub(super) fn RegisterClassExW(lpwcx: *const WndClassExW) -> u16;
    pub(super) fn CreateWindowExW(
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
    pub(super) fn DestroyWindow(hwnd: Hwnd) -> i32;
    pub(super) fn DefWindowProcW(hwnd: Hwnd, msg: u32, w_param: usize, l_param: isize) -> isize;
    pub(super) fn LoadCursorW(h_instance: Hinstance, lp_cursor_name: *const u16) -> Hcursor;
    pub(super) fn GetDC(hwnd: Hwnd) -> Hdc;
    pub(super) fn ReleaseDC(hwnd: Hwnd, hdc: Hdc) -> i32;
    pub(super) fn UpdateLayeredWindow(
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
    pub(super) fn SetWindowPos(
        hwnd: Hwnd,
        hwnd_insert_after: Hwnd,
        x: i32,
        y: i32,
        cx: i32,
        cy: i32,
        u_flags: u32,
    ) -> i32;
    pub(super) fn IsWindow(hwnd: Hwnd) -> i32;
    pub(super) fn IsWindowVisible(hwnd: Hwnd) -> i32;
    pub(super) fn GetWindow(hwnd: Hwnd, u_cmd: u32) -> Hwnd;
    #[cfg(target_pointer_width = "64")]
    pub(super) fn GetWindowLongPtrW(hwnd: Hwnd, n_index: i32) -> isize;
    #[cfg(target_pointer_width = "64")]
    pub(super) fn SetWindowLongPtrW(hwnd: Hwnd, n_index: i32, dw_new_long: isize) -> isize;
    #[cfg(not(target_pointer_width = "64"))]
    pub(super) fn GetWindowLongW(hwnd: Hwnd, n_index: i32) -> i32;
    #[cfg(not(target_pointer_width = "64"))]
    pub(super) fn SetWindowLongW(hwnd: Hwnd, n_index: i32, dw_new_long: i32) -> i32;
    pub(super) fn DrawTextW(
        hdc: Hdc,
        lpch_text: *const u16,
        cch_text: i32,
        lprc: *mut Rect,
        format: u32,
    ) -> i32;
}

#[link(name = "dwmapi")]
extern "system" {
    pub(super) fn DwmSetWindowAttribute(
        hwnd: Hwnd,
        dw_attribute: u32,
        pv_attribute: *const core::ffi::c_void,
        cb_attribute: u32,
    ) -> i32;
}

#[link(name = "gdi32")]
extern "system" {
    pub(super) fn CreateCompatibleDC(hdc: Hdc) -> Hdc;
    pub(super) fn DeleteDC(hdc: Hdc) -> i32;
    pub(super) fn CreateDIBSection(
        hdc: Hdc,
        pbmi: *const BitmapInfo,
        usage: u32,
        ppv_bits: *mut *mut core::ffi::c_void,
        h_section: *mut core::ffi::c_void,
        offset: u32,
    ) -> Hbitmap;
    pub(super) fn CreateFontW(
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
    pub(super) fn SetBkMode(hdc: Hdc, mode: i32) -> i32;
    pub(super) fn SetTextColor(hdc: Hdc, color: u32) -> u32;
    pub(super) fn GdiFlush() -> i32;
    pub(super) fn SelectObject(hdc: Hdc, h: Hgdiobj) -> Hgdiobj;
    pub(super) fn DeleteObject(ho: Hgdiobj) -> i32;
}

#[link(name = "shell32")]
extern "system" {
    pub(super) fn ShellExecuteW(
        hwnd: *mut core::ffi::c_void,
        lp_operation: *const u16,
        lp_file: *const u16,
        lp_parameters: *const u16,
        lp_directory: *const u16,
        n_show_cmd: i32,
    ) -> usize;
    pub(super) fn SHQueryUserNotificationState(pquns: *mut i32) -> i32;
    pub(super) fn SHChangeNotify(w_event_id: i32, u_flags: u32, dw_item1: *const core::ffi::c_void, dw_item2: *const core::ffi::c_void);
}

#[link(name = "advapi32")]
extern "system" {
    pub(super) fn RegCreateKeyExW(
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
    pub(super) fn RegOpenKeyExW(
        h_key: isize,
        lp_sub_key: *const u16,
        ul_options: u32,
        sam_desired: u32,
        phk_result: *mut isize,
    ) -> i32;
    pub(super) fn RegQueryValueExW(
        h_key: isize,
        lp_value_name: *const u16,
        lp_reserved: *mut u32,
        lp_type: *mut u32,
        lp_data: *mut u8,
        lpcb_data: *mut u32,
    ) -> i32;
    pub(super) fn RegSetValueExW(
        h_key: isize,
        lp_value_name: *const u16,
        reserved: u32,
        dw_type: u32,
        lp_data: *const u8,
        cb_data: u32,
    ) -> i32;
    pub(super) fn RegCloseKey(h_key: isize) -> i32;
}

#[link(name = "shlwapi")]
extern "system" {
    pub(super) fn AssocQueryStringW(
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
    pub(super) fn GetModuleHandleW(lp_module_name: *const u16) -> Hinstance;
    pub(super) fn GetLastError() -> u32;
    pub(super) fn GetUserDefaultUILanguage() -> u16;
    pub(super) fn GetCurrentPackageFullName(
        package_full_name_length: *mut u32,
        package_full_name: *mut u16,
    ) -> i32;
    pub(super) fn GetCurrentApplicationUserModelId(
        application_user_model_id_length: *mut u32,
        application_user_model_id: *mut u16,
    ) -> i32;
    pub(super) fn ReplaceFileW(
        lp_replaced_file_name: *const u16,
        lp_replacement_file_name: *const u16,
        lp_backup_file_name: *const u16,
        dw_replace_flags: u32,
        lp_exclude: *mut std::ffi::c_void,
        lp_reserved: *mut std::ffi::c_void,
    ) -> i32;
    pub(super) fn MoveFileExW(
        lp_existing_file_name: *const u16,
        lp_new_file_name: *const u16,
        dw_flags: u32,
    ) -> i32;
    pub(super) fn GetFileAttributesW(lp_file_name: *const u16) -> u32;
    pub(super) fn SetFileAttributesW(lp_file_name: *const u16, dw_file_attributes: u32) -> i32;
}

#[link(name = "ntdll")]
extern "system" {
    pub(super) fn RtlGetVersion(lp_version_information: *mut OsVersionInfoW) -> i32;
}

pub(super) fn to_wide_null(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(Some(0)).collect()
}

pub(super) fn path_to_wide_null(path: &Path) -> Vec<u16> {
    path.as_os_str().encode_wide().chain(Some(0)).collect()
}
