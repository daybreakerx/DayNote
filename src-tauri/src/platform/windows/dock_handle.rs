use std::collections::HashMap;
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

use tauri::AppHandle;

use crate::platform::{render_dock_handle_bgra, DockHandleVisual};

use super::ffi::{
    to_wide_null, BitmapInfo, BitmapInfoHeader, BlendFunction, CreateCompatibleDC,
    CreateDIBSection, CreateWindowExW, DefWindowProcW, DeleteDC, DeleteObject, DestroyWindow,
    GetDC, GetLastError, GetModuleHandleW, Hinstance, Hwnd, IsWindow, LoadCursorW, Point,
    RegisterClassExW, ReleaseDC, RgbQuad, SelectObject, SetWindowPos, ShowWindow, Size,
    UpdateLayeredWindow, WndClassExW, AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, DIB_RGB_COLORS,
    DOCK_HANDLE_CLASS_NAME, ERROR_CLASS_ALREADY_EXISTS, HWND_TOPMOST, IDC_HAND, MA_NOACTIVATE,
    SWP_NOACTIVATE, SWP_SHOWWINDOW, SW_SHOWNOACTIVATE, ULW_ALPHA, WM_MOUSEACTIVATE, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};
use super::window_style::ensure_hwnd_topmost_no_activate;

static DOCK_HANDLES: OnceLock<Mutex<HashMap<String, isize>>> = OnceLock::new();
static DOCK_HANDLE_CLASS_REGISTERED: AtomicBool = AtomicBool::new(false);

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
