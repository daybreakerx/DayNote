use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

use tauri::AppHandle;

use crate::platform::{
    apply_alpha_mask_and_premultiply, compute_native_tooltip_position,
    render_native_tooltip_background, NativeTooltipVisual, TooltipBadgeRect,
};

use super::ffi::{
    rgb_colorref, to_wide_null, BitmapInfo, BitmapInfoHeader, BlendFunction, CreateCompatibleDC,
    CreateDIBSection, CreateFontW, CreateWindowExW, DefWindowProcW, DeleteDC, DeleteObject,
    DestroyWindow, DrawTextW, GdiFlush, GetDC, GetLastError, GetModuleHandleW, Hfont, Hinstance,
    Hwnd, IsWindow, Point, Rect, RegisterClassExW, ReleaseDC, RgbQuad, SelectObject, SetBkMode,
    SetTextColor, SetWindowPos, ShowWindow, Size, UpdateLayeredWindow, WndClassExW, AC_SRC_ALPHA,
    AC_SRC_OVER, ANTIALIASED_QUALITY, BI_RGB, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DEFAULT_PITCH,
    DIB_RGB_COLORS, DT_CALCRECT, DT_CENTER, DT_END_ELLIPSIS, DT_NOPREFIX, DT_SINGLELINE,
    DT_VCENTER, ERROR_CLASS_ALREADY_EXISTS, FW_MEDIUM, HTTRANSPARENT, HWND_TOPMOST, MA_NOACTIVATE,
    NATIVE_TOOLTIP_CLASS_NAME, OUT_DEFAULT_PRECIS, SWP_NOACTIVATE, SWP_SHOWWINDOW, SW_HIDE,
    TRANSPARENT_BK, ULW_ALPHA, WM_MOUSEACTIVATE,
    WM_NCHITTEST, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_EX_TRANSPARENT, WS_POPUP,
};

#[derive(Default)]
struct NativeTooltipState {
    hwnd: isize,
    owner_label: Option<String>,
    active_tooltip_id: Option<String>,
    gen: u64,
    app_handle: Option<AppHandle>,
}

static NATIVE_TOOLTIP_STATE: OnceLock<Mutex<NativeTooltipState>> = OnceLock::new();
static NATIVE_TOOLTIP_CLASS_REGISTERED: AtomicBool = AtomicBool::new(false);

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
