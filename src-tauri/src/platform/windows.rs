use std::collections::HashMap;
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::ptr;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Mutex, OnceLock};

use tauri::{AppHandle, WebviewWindow};

use super::{compute_round_rect_region_params, render_dock_handle_bgra, DockHandleVisual, ROUND_CORNER_RADIUS_LOGICAL};

type Hwnd = *mut core::ffi::c_void;
type Hinstance = *mut core::ffi::c_void;
type Hicon = *mut core::ffi::c_void;
type Hcursor = *mut core::ffi::c_void;
type Hbrush = *mut core::ffi::c_void;
type Hmenu = *mut core::ffi::c_void;
type Hdc = *mut core::ffi::c_void;
type Hbitmap = *mut core::ffi::c_void;
type Hgdiobj = *mut core::ffi::c_void;
type Hrgn = *mut core::ffi::c_void;
type WndProc = unsafe extern "system" fn(Hwnd, u32, usize, isize) -> isize;

const VK_LBUTTON: i32 = 0x01;
const SW_SHOWNORMAL: i32 = 1;
const SW_SHOWNOACTIVATE: i32 = 4;
const ERROR_SUCCESS: i32 = 0;
const ERROR_INSUFFICIENT_BUFFER: i32 = 122;
const ERROR_CLASS_ALREADY_EXISTS: u32 = 1410;

const WS_POPUP: u32 = 0x8000_0000;
const WS_EX_TOPMOST: u32 = 0x0000_0008;
const WS_EX_TOOLWINDOW: u32 = 0x0000_0080;
const WS_EX_LAYERED: u32 = 0x0008_0000;
const WS_EX_NOACTIVATE: u32 = 0x0800_0000;

const SWP_NOACTIVATE: u32 = 0x0010;
const SWP_SHOWWINDOW: u32 = 0x0040;
const HWND_TOPMOST: Hwnd = -1isize as Hwnd;

const WM_MOUSEACTIVATE: u32 = 0x0021;
const MA_NOACTIVATE: isize = 3;
const IDC_HAND: *const u16 = 32649usize as *const u16;

const BI_RGB: u32 = 0;
const DIB_RGB_COLORS: u32 = 0;
const AC_SRC_OVER: u8 = 0x00;
const AC_SRC_ALPHA: u8 = 0x01;
const ULW_ALPHA: u32 = 0x0000_0002;
const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
const DWMWCP_ROUND: u32 = 2;
const S_OK: i32 = 0;
const E_INVALIDARG: i32 = 0x8007_0057u32 as i32;
const DWM_CORNERS_UNKNOWN: u8 = 0;
const DWM_CORNERS_SUPPORTED: u8 = 1;
const DWM_CORNERS_UNSUPPORTED: u8 = 2;

const DOCK_HANDLE_CLASS_NAME: &str = "DayNoteDockHandleWindow";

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
struct Rect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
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

#[link(name = "user32")]
extern "system" {
    fn GetAsyncKeyState(vkey: i32) -> i16;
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
    fn IsZoomed(hwnd: Hwnd) -> i32;
    fn IsIconic(hwnd: Hwnd) -> i32;
    fn GetWindowRect(hwnd: Hwnd, lp_rect: *mut Rect) -> i32;
    fn SetWindowRgn(hwnd: Hwnd, h_rgn: Hrgn, b_redraw: i32) -> i32;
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
    fn SelectObject(hdc: Hdc, h: Hgdiobj) -> Hgdiobj;
    fn DeleteObject(ho: Hgdiobj) -> i32;
    fn CreateRoundRectRgn(
        x1: i32,
        y1: i32,
        x2: i32,
        y2: i32,
        w: i32,
        h: i32,
    ) -> Hrgn;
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
    fn GetModuleHandleW(lp_module_name: *const u16) -> Hinstance;
    fn GetLastError() -> u32;
    fn GetCurrentPackageFullName(
        package_full_name_length: *mut u32,
        package_full_name: *mut u16,
    ) -> i32;
}

static DOCK_HANDLES: OnceLock<Mutex<HashMap<String, isize>>> = OnceLock::new();
static DOCK_HANDLE_CLASS_REGISTERED: AtomicBool = AtomicBool::new(false);
static DWM_CORNERS_STATE: AtomicU8 = AtomicU8::new(DWM_CORNERS_UNKNOWN);
static APPLIED_ROUND_REGIONS: OnceLock<Mutex<HashMap<isize, (i32, i32, i32)>>> = OnceLock::new();

fn dock_handles_map() -> &'static Mutex<HashMap<String, isize>> {
    DOCK_HANDLES.get_or_init(|| Mutex::new(HashMap::new()))
}

fn applied_round_regions_map() -> &'static Mutex<HashMap<isize, (i32, i32, i32)>> {
    APPLIED_ROUND_REGIONS.get_or_init(|| Mutex::new(HashMap::new()))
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

unsafe fn apply_round_rect_region_fallback(window: &WebviewWindow, hwnd: Hwnd) {
    if hwnd.is_null() || IsIconic(hwnd) != 0 {
        return;
    }

    let hwnd_key = hwnd as isize;
    if IsZoomed(hwnd) != 0 {
        let had_region = applied_round_regions_map()
            .lock()
            .ok()
            .and_then(|mut map| map.remove(&hwnd_key))
            .is_some();
        if had_region {
            let _ = SetWindowRgn(hwnd, ptr::null_mut(), 1);
        }
        return;
    }

    let mut rect = Rect {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    if GetWindowRect(hwnd, &mut rect) == 0 {
        return;
    }
    let width = rect.right.saturating_sub(rect.left);
    let height = rect.bottom.saturating_sub(rect.top);
    let scale = window.scale_factor().ok().unwrap_or(1.0);
    let Some((x1, y1, x2, y2, ellipse_w, ellipse_h)) =
        compute_round_rect_region_params(width, height, scale, ROUND_CORNER_RADIUS_LOGICAL)
    else {
        return;
    };

    let signature = (width, height, ellipse_w);
    if let Ok(map) = applied_round_regions_map().lock() {
        if map.get(&hwnd_key) == Some(&signature) {
            return;
        }
    }

    let hrgn = CreateRoundRectRgn(x1, y1, x2, y2, ellipse_w, ellipse_h);
    if hrgn.is_null() {
        return;
    }

    // On success, the system takes ownership of `hrgn` and must NOT be deleted.
    // On failure, we must call `DeleteObject` to avoid leaking the GDI region handle.
    if SetWindowRgn(hwnd, hrgn, 1) != 0 {
        if let Ok(mut map) = applied_round_regions_map().lock() {
            map.insert(hwnd_key, signature);
        }
    } else {
        DeleteObject(hrgn);
    }
}

pub fn apply_rounded_window_corners(window: &WebviewWindow) {
    let Ok(hwnd) = window.hwnd() else {
        return;
    };

    match DWM_CORNERS_STATE.load(Ordering::Acquire) {
        DWM_CORNERS_SUPPORTED => return,
        DWM_CORNERS_UNSUPPORTED => unsafe {
            apply_round_rect_region_fallback(window, hwnd.0);
            return;
        },
        _ => {}
    }

    let preference = DWMWCP_ROUND;
    let hr = unsafe {
        DwmSetWindowAttribute(
            hwnd.0,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &preference as *const u32 as *const core::ffi::c_void,
            std::mem::size_of::<u32>() as u32,
        )
    };
    if hr == S_OK {
        DWM_CORNERS_STATE.store(DWM_CORNERS_SUPPORTED, Ordering::Release);
        let had_fallback = applied_round_regions_map()
            .lock()
            .ok()
            .and_then(|mut map| map.remove(&(hwnd.0 as isize)))
            .is_some();
        if had_fallback {
            unsafe {
                let _ = SetWindowRgn(hwnd.0, ptr::null_mut(), 1);
            }
        }
        return;
    }
    if hr == E_INVALIDARG {
        DWM_CORNERS_STATE.store(DWM_CORNERS_UNSUPPORTED, Ordering::Release);
    }
    unsafe {
        apply_round_rect_region_fallback(window, hwnd.0);
    }
}

pub fn rounded_window_corner_key(window: &WebviewWindow) -> Option<isize> {
    window.hwnd().ok().map(|hwnd| hwnd.0 as isize)
}

pub fn clear_rounded_window_corner_cache(window_key: Option<isize>) {
    if let Some(key) = window_key {
        if let Ok(mut map) = applied_round_regions_map().lock() {
            map.remove(&key);
        }
    }
}

pub fn apply_sticky_window_style(window: &WebviewWindow) {
    // Keep sticky notes unobtrusive on the Windows taskbar; managed via system tray.
    let _ = window.set_skip_taskbar(true);
    apply_rounded_window_corners(window);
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
