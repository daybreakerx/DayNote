use std::path::Path;

use daynote_core::DockEdge;
use tauri::{AppHandle, WebviewWindow};

#[cfg(target_os = "windows")]
mod windows;

#[cfg(target_os = "macos")]
mod macos;

#[cfg(target_os = "linux")]
mod linux;

pub const WIN10_POPUP_SHADOW_PAD: f64 = 8.0;

/// Visual specification for a native docked-edge bookmark handle window in physical pixels.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DockHandleVisual {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub edge: DockEdge,
    pub corner_radius_px: i32,
    pub colors_rgb: Vec<(u8, u8, u8)>,
    pub border_rgb: (u8, u8, u8),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeTooltipAlign {
    Start,
    Center,
    End,
}

impl NativeTooltipAlign {
    pub fn from_str_lossy(raw: &str) -> Self {
        match raw {
            "start" => Self::Start,
            "end" => Self::End,
            _ => Self::Center,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeTooltipSide {
    Top,
    Bottom,
    Left,
    Right,
}

impl NativeTooltipSide {
    pub fn from_str_lossy(raw: &str) -> Self {
        match raw {
            "top" => Self::Top,
            "left" => Self::Left,
            "right" => Self::Right,
            _ => Self::Bottom,
        }
    }
}

/// Physical-pixel anchor and text specification for a native layered popup tooltip.
#[derive(Debug, Clone, PartialEq)]
pub struct NativeTooltipVisual {
    pub owner_label: String,
    pub tooltip_id: String,
    pub content: String,
    pub shortcut: Option<String>,
    pub anchor_x_phys: i32,
    pub anchor_w_phys: i32,
    pub win_top_phys: i32,
    pub win_bottom_phys: i32,
    pub work_x: i32,
    pub work_y: i32,
    pub work_width: i32,
    pub work_height: i32,
    pub scale: f64,
    pub align: NativeTooltipAlign,
    pub preferred_side: NativeTooltipSide,
}

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct TooltipBadgeRect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub radius: f64,
}

/// Marks a temporary file as hidden on platforms that use file attributes (Windows).
pub fn set_hidden_file_attribute(path: &Path) {
    #[cfg(target_os = "windows")]
    windows::set_hidden_file_attribute(path);
    #[cfg(not(target_os = "windows"))]
    let _ = path;
}

/// Atomically replaces `target` with `tmp_path` without leaving a `.bak` file.
pub fn atomic_replace_file(tmp_path: &Path, target: &Path) -> std::io::Result<()> {
    #[cfg(target_os = "windows")]
    {
        return windows::atomic_replace_file(tmp_path, target);
    }
    #[cfg(not(target_os = "windows"))]
    {
        std::fs::rename(tmp_path, target)
    }
}

/// Returns true when the current OS requires transparent CSS rounded corners (Windows 10)
/// instead of native DWM window corner rounding (Windows 11+).
pub fn uses_css_rounded_frame() -> bool {
    #[cfg(target_os = "windows")]
    {
        return windows::uses_css_rounded_frame();
    }
    #[cfg(target_os = "macos")]
    {
        return macos::uses_css_rounded_frame();
    }
    #[cfg(target_os = "linux")]
    {
        return linux::uses_css_rounded_frame();
    }
    #[allow(unreachable_code)]
    false
}

/// Logical outer padding reserved around popup/panel cards for CSS drop-shadows on Windows 10.
pub fn popup_shadow_pad_logical() -> f64 {
    if uses_css_rounded_frame() {
        WIN10_POPUP_SHADOW_PAD
    } else {
        0.0
    }
}

/// Applies native rounded window corners on platforms that support it (e.g. Windows 11 DWM).
pub fn apply_rounded_window_corners(window: &WebviewWindow) {
    #[cfg(target_os = "windows")]
    windows::apply_rounded_window_corners(window);

    #[cfg(target_os = "macos")]
    macos::apply_rounded_window_corners(window);

    #[cfg(target_os = "linux")]
    linux::apply_rounded_window_corners(window);
}

/// Suppresses taskbar representation for floating/popup windows (Win32 `WS_EX_TOOLWINDOW` +
/// `set_skip_taskbar(true)` on Windows, `set_skip_taskbar(true)` on Linux).
pub fn apply_tool_window_style(window: &WebviewWindow) {
    #[cfg(target_os = "windows")]
    windows::apply_tool_window_style(window);

    #[cfg(target_os = "macos")]
    macos::apply_tool_window_style(window);

    #[cfg(target_os = "linux")]
    linux::apply_tool_window_style(window);
}

/// Applies platform-specific window styling/behavior (e.g. Windows taskbar skip / DWM corners,
/// macOS window level & collection behavior). Isolated here so macOS/Linux porting stays clean.
pub fn apply_sticky_window_style(window: &WebviewWindow) {
    #[cfg(target_os = "windows")]
    windows::apply_sticky_window_style(window);

    #[cfg(target_os = "macos")]
    macos::apply_sticky_window_style(window);

    #[cfg(target_os = "linux")]
    linux::apply_sticky_window_style(window);
}

/// Creates or updates a lightweight native edge-tag popup window for a docked-hidden sticky note.
pub fn show_or_update_dock_handle(app: &AppHandle, key: &str, visual: DockHandleVisual) {
    #[cfg(target_os = "windows")]
    windows::show_or_update_dock_handle(app, key, visual);

    #[cfg(target_os = "macos")]
    macos::show_or_update_dock_handle(app, key, visual);

    #[cfg(target_os = "linux")]
    linux::show_or_update_dock_handle(app, key, visual);
}

/// Destroys the native edge-tag popup window associated with `key`, if any.
pub fn remove_dock_handle(app: &AppHandle, key: &str) {
    #[cfg(target_os = "windows")]
    windows::remove_dock_handle(app, key);

    #[cfg(target_os = "macos")]
    macos::remove_dock_handle(app, key);

    #[cfg(target_os = "linux")]
    linux::remove_dock_handle(app, key);
}

/// Destroys all active native edge-tag popup windows.
pub fn clear_all_dock_handles(app: &AppHandle) {
    #[cfg(target_os = "windows")]
    windows::clear_all_dock_handles(app);

    #[cfg(target_os = "macos")]
    macos::clear_all_dock_handles(app);

    #[cfg(target_os = "linux")]
    linux::clear_all_dock_handles(app);
}

/// Shows or updates the singleton native layered tooltip window.
/// Returns `Ok(true)` when handled natively (Windows) or `Ok(false)` to fall back to DOM tooltips.
pub fn show_native_tooltip(
    app: &AppHandle,
    visual: NativeTooltipVisual,
) -> Result<bool, String> {
    #[cfg(target_os = "windows")]
    {
        return windows::show_native_tooltip(app, visual);
    }
    #[cfg(target_os = "macos")]
    {
        return macos::show_native_tooltip(app, visual);
    }
    #[cfg(target_os = "linux")]
    {
        return linux::show_native_tooltip(app, visual);
    }
    #[allow(unreachable_code)]
    Ok(false)
}

/// Hides the native tooltip if owned by `owner_label` (and matching `tooltip_id` when `Some`).
pub fn hide_native_tooltip(app: &AppHandle, owner_label: &str, tooltip_id: Option<&str>) {
    #[cfg(target_os = "windows")]
    windows::hide_native_tooltip(app, owner_label, tooltip_id);

    #[cfg(target_os = "macos")]
    macos::hide_native_tooltip(app, owner_label, tooltip_id);

    #[cfg(target_os = "linux")]
    linux::hide_native_tooltip(app, owner_label, tooltip_id);
}

/// Hides the native tooltip if currently owned by `owner_label`.
pub fn hide_native_tooltip_for_owner(owner_label: &str) {
    #[cfg(target_os = "windows")]
    windows::hide_native_tooltip_for_owner(owner_label);

    #[cfg(target_os = "macos")]
    macos::hide_native_tooltip_for_owner(owner_label);

    #[cfg(target_os = "linux")]
    linux::hide_native_tooltip_for_owner(owner_label);
}

/// Destroys the singleton native tooltip window during application shutdown.
pub fn destroy_native_tooltip() {
    #[cfg(target_os = "windows")]
    windows::destroy_native_tooltip();

    #[cfg(target_os = "macos")]
    macos::destroy_native_tooltip();

    #[cfg(target_os = "linux")]
    linux::destroy_native_tooltip();
}

/// Computes the physical `(x, y)` origin for a native tooltip anchored horizontally to a trigger
/// button and vertically outside the collapsed host window edge, clamped inside `work_area`.
#[allow(clippy::too_many_arguments)]
pub fn compute_native_tooltip_position(
    anchor_x_phys: i32,
    anchor_w_phys: i32,
    win_top_phys: i32,
    win_bottom_phys: i32,
    tip_w: i32,
    tip_h: i32,
    work_x: i32,
    work_y: i32,
    work_width: i32,
    work_height: i32,
    scale: f64,
    align: NativeTooltipAlign,
    preferred_side: NativeTooltipSide,
) -> (i32, i32) {
    let safe_scale = if scale.is_finite() && scale > 0.1 {
        scale
    } else {
        1.0
    };
    let gap = (6.0 * safe_scale).round().max(1.0) as i32;
    let margin = (6.0 * safe_scale).round().max(1.0) as i32;
    let work_right = work_x + work_width;
    let work_bottom = work_y + work_height;

    let min_x = work_x + margin;
    let max_x = (work_right - tip_w - margin).max(min_x);
    let min_y = work_y + margin;
    let max_y = (work_bottom - tip_h - margin).max(min_y);

    let raw_x = match align {
        NativeTooltipAlign::Start => anchor_x_phys,
        NativeTooltipAlign::End => anchor_x_phys + anchor_w_phys - tip_w,
        NativeTooltipAlign::Center => anchor_x_phys + (anchor_w_phys - tip_w) / 2,
    };
    let x = raw_x.clamp(min_x, max_x);

    let above_y = win_top_phys - tip_h - gap;
    let below_y = win_bottom_phys + gap;

    let raw_y = match preferred_side {
        NativeTooltipSide::Top => {
            if above_y >= min_y {
                above_y
            } else if below_y + tip_h <= work_bottom - margin {
                below_y
            } else {
                above_y
            }
        }
        NativeTooltipSide::Bottom | NativeTooltipSide::Left | NativeTooltipSide::Right => {
            if below_y + tip_h <= work_bottom - margin {
                below_y
            } else {
                above_y
            }
        }
    };
    let y = raw_y.clamp(min_y, max_y);
    (x, y)
}

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
fn point_in_rounded_rect(px: f64, py: f64, x0: f64, y0: f64, w: f64, h: f64, r: f64) -> bool {
    if px < x0 || px > x0 + w || py < y0 || py > y0 + h {
        return false;
    }
    if r <= 0.0 {
        return true;
    }
    let lx = px - x0;
    let ly = py - y0;
    let dx = if lx < r {
        r - lx
    } else if lx > w - r {
        lx - (w - r)
    } else {
        0.0
    };
    let dy = if ly < r {
        r - ly
    } else if ly > h - r {
        ly - (h - r)
    } else {
        0.0
    };
    dx * dx + dy * dy <= r * r
}

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
fn rounded_rect_inner_distance(cx: f64, cy: f64, w: f64, h: f64, r: f64) -> f64 {
    let hx = w * 0.5;
    let hy = h * 0.5;
    let px = (cx - hx).abs() - (hx - r);
    let py = (cy - hy).abs() - (hy - r);
    let outside = px.max(0.0).hypot(py.max(0.0));
    let inside = px.max(py).min(0.0);
    -(outside + inside - r)
}

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
fn blend_over_rgb(bg: (f64, f64, f64), fg: (f64, f64, f64), alpha: f64) -> (f64, f64, f64) {
    let a = alpha.clamp(0.0, 1.0);
    let inv = 1.0 - a;
    (
        bg.0 * inv + fg.0 * a,
        bg.1 * inv + fg.1 * a,
        bg.2 * inv + fg.2 * a,
    )
}

/// Renders the unpremultiplied BGRA background buffer (`#26231E`, 1px `rgba(255,255,255,0.10)`
/// inner border, optional shortcut badge `rgba(255,255,255,0.14)`) and 4x4 supersampled
/// rounded-rect alpha mask (target interior opacity `242` ~= 95%) for a native tooltip DIB.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub(crate) fn render_native_tooltip_background(
    width: usize,
    height: usize,
    radius: f64,
    badge: Option<TooltipBadgeRect>,
) -> (Vec<u8>, Vec<u8>) {
    const SUBSAMPLES: [f64; 4] = [0.125, 0.375, 0.625, 0.875];
    const BASE_RGB: (f64, f64, f64) = (0x26 as f64, 0x23 as f64, 0x1E as f64);
    const WHITE_RGB: (f64, f64, f64) = (255.0, 255.0, 255.0);
    const TARGET_OPACITY: f64 = 242.0;

    let w = width.max(1);
    let h = height.max(1);
    let wf = w as f64;
    let hf = h as f64;
    let r = radius.clamp(0.0, (wf * 0.5).min(hf * 0.5));

    let mut bgra = vec![0u8; w * h * 4];
    let mut alpha_mask = vec![0u8; w * h];

    let badge_f = badge.and_then(|b| {
        if b.width > 0 && b.height > 0 {
            let bw = b.width as f64;
            let bh = b.height as f64;
            let br = b.radius.clamp(0.0, (bw * 0.5).min(bh * 0.5));
            Some((b.x as f64, b.y as f64, bw, bh, br))
        } else {
            None
        }
    });

    for y in 0..h {
        let cy = y as f64 + 0.5;
        let y0 = y as f64;
        let y1 = y0 + 1.0;
        let near_corner_y = r > 0.0 && (y0 < r || y1 > hf - r);

        for x in 0..w {
            let cx = x as f64 + 0.5;
            let x0 = x as f64;
            let x1 = x0 + 1.0;
            let in_corner_box = near_corner_y && (x0 < r || x1 > wf - r);

            let coverage = if in_corner_box {
                let mut inside_count = 0u32;
                for &oy in &SUBSAMPLES {
                    let py = y0 + oy;
                    for &ox in &SUBSAMPLES {
                        if point_in_rounded_rect(x0 + ox, py, 0.0, 0.0, wf, hf, r) {
                            inside_count += 1;
                        }
                    }
                }
                inside_count as f64 / 16.0
            } else {
                1.0
            };

            let mask_idx = y * w + x;
            let alpha_u8 = (coverage * TARGET_OPACITY).round().clamp(0.0, 255.0) as u8;
            alpha_mask[mask_idx] = alpha_u8;

            if alpha_u8 == 0 {
                continue;
            }

            let mut color = BASE_RGB;

            if let Some((bx, by, bw, bh, br)) = badge_f {
                if x1 > bx && x0 < bx + bw && y1 > by && y0 < by + bh {
                    let mut badge_inside = 0u32;
                    for &oy in &SUBSAMPLES {
                        let py = y0 + oy;
                        for &ox in &SUBSAMPLES {
                            if point_in_rounded_rect(x0 + ox, py, bx, by, bw, bh, br) {
                                badge_inside += 1;
                            }
                        }
                    }
                    if badge_inside > 0 {
                        let badge_cov = badge_inside as f64 / 16.0;
                        color = blend_over_rgb(color, WHITE_RGB, 0.14 * badge_cov);
                    }
                }
            }

            if rounded_rect_inner_distance(cx, cy, wf, hf, r) < 1.0 {
                color = blend_over_rgb(color, WHITE_RGB, 0.10);
            }

            let idx = mask_idx * 4;
            bgra[idx] = color.2.round().clamp(0.0, 255.0) as u8;
            bgra[idx + 1] = color.1.round().clamp(0.0, 255.0) as u8;
            bgra[idx + 2] = color.0.round().clamp(0.0, 255.0) as u8;
            bgra[idx + 3] = 255;
        }
    }

    (bgra, alpha_mask)
}

/// Restores each pixel's alpha channel from `alpha_mask` (repairing alpha bytes cleared by
/// GDI `DrawTextW`) and premultiplies `(B, G, R)` for `UpdateLayeredWindow(AC_SRC_ALPHA)`.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub(crate) fn apply_alpha_mask_and_premultiply(bgra: &mut [u8], alpha_mask: &[u8]) {
    for (px, &alpha) in bgra.chunks_exact_mut(4).zip(alpha_mask.iter()) {
        if alpha == 0 {
            px[0] = 0;
            px[1] = 0;
            px[2] = 0;
            px[3] = 0;
        } else {
            let a = alpha as u16;
            px[0] = ((px[0] as u16 * a + 127) / 255) as u8;
            px[1] = ((px[1] as u16 * a + 127) / 255) as u8;
            px[2] = ((px[2] as u16 * a + 127) / 255) as u8;
            px[3] = alpha;
        }
    }
}

/// Renders a 32-bit premultiplied BGRA top-down pixel buffer for a docked bookmark handle.
///
/// Only the two screen-inner corners are anti-aliased and rounded with `corner_radius_px`;
/// the screen-outer edge stays 100% flush flat. Multi-color tabs render as vertical stripes
/// on Left/Right edges and horizontal stripes on the Top edge, with a 1px `border_rgb` outline
/// along the screen-inner perimeter and caps matching the note's titlebar and border theme.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub(crate) fn render_dock_handle_bgra(visual: &DockHandleVisual) -> Vec<u8> {
    const FALLBACK_COLOR: (u8, u8, u8) = (0xF5, 0xED, 0xC0);
    const SUBSAMPLES: [f64; 4] = [0.125, 0.375, 0.625, 0.875];

    let w = visual.width.max(1) as usize;
    let h = visual.height.max(1) as usize;
    let wf = w as f64;
    let hf = h as f64;

    let max_radius = match visual.edge {
        DockEdge::Left | DockEdge::Right => wf.min(hf / 2.0),
        DockEdge::Top => (wf / 2.0).min(hf),
    };
    let radius = (visual.corner_radius_px.max(0) as f64).min(max_radius);
    let r2 = radius * radius;

    let colors = if visual.colors_rgb.is_empty() {
        &[FALLBACK_COLOR][..]
    } else {
        visual.colors_rgb.as_slice()
    };

    let point_inside = |px: f64, py: f64| -> bool {
        if radius <= 0.0 {
            return true;
        }
        match visual.edge {
            DockEdge::Left => {
                if px > wf - radius && py < radius {
                    let dx = px - (wf - radius);
                    let dy = py - radius;
                    dx * dx + dy * dy <= r2
                } else if px > wf - radius && py > hf - radius {
                    let dx = px - (wf - radius);
                    let dy = py - (hf - radius);
                    dx * dx + dy * dy <= r2
                } else {
                    true
                }
            }
            DockEdge::Right => {
                if px < radius && py < radius {
                    let dx = px - radius;
                    let dy = py - radius;
                    dx * dx + dy * dy <= r2
                } else if px < radius && py > hf - radius {
                    let dx = px - radius;
                    let dy = py - (hf - radius);
                    dx * dx + dy * dy <= r2
                } else {
                    true
                }
            }
            DockEdge::Top => {
                if px < radius && py > hf - radius {
                    let dx = px - radius;
                    let dy = py - (hf - radius);
                    dx * dx + dy * dy <= r2
                } else if px > wf - radius && py > hf - radius {
                    let dx = px - (wf - radius);
                    let dy = py - (hf - radius);
                    dx * dx + dy * dy <= r2
                } else {
                    true
                }
            }
        }
    };

    let inner_edge_distance = |cx: f64, cy: f64| -> f64 {
        match visual.edge {
            DockEdge::Left => {
                if radius > 0.0 && cx > wf - radius && cy < radius {
                    radius - (cx - (wf - radius)).hypot(cy - radius)
                } else if radius > 0.0 && cx > wf - radius && cy > hf - radius {
                    radius - (cx - (wf - radius)).hypot(cy - (hf - radius))
                } else {
                    cy.min(hf - cy).min(wf - cx)
                }
            }
            DockEdge::Right => {
                if radius > 0.0 && cx < radius && cy < radius {
                    radius - (cx - radius).hypot(cy - radius)
                } else if radius > 0.0 && cx < radius && cy > hf - radius {
                    radius - (cx - radius).hypot(cy - (hf - radius))
                } else {
                    cy.min(hf - cy).min(cx)
                }
            }
            DockEdge::Top => {
                if radius > 0.0 && cx < radius && cy > hf - radius {
                    radius - (cx - radius).hypot(cy - (hf - radius))
                } else if radius > 0.0 && cx > wf - radius && cy > hf - radius {
                    radius - (cx - (wf - radius)).hypot(cy - (hf - radius))
                } else {
                    cx.min(wf - cx).min(hf - cy)
                }
            }
        }
    };

    let in_corner_box = |x: usize, y: usize| -> bool {
        if radius <= 0.0 {
            return false;
        }
        let x0 = x as f64;
        let x1 = x0 + 1.0;
        let y0 = y as f64;
        let y1 = y0 + 1.0;
        match visual.edge {
            DockEdge::Left => x1 > wf - radius && (y0 < radius || y1 > hf - radius),
            DockEdge::Right => x0 < radius && (y0 < radius || y1 > hf - radius),
            DockEdge::Top => y1 > hf - radius && (x0 < radius || x1 > wf - radius),
        }
    };

    let mut buffer = vec![0u8; w * h * 4];
    for y in 0..h {
        let cy = y as f64 + 0.5;
        for x in 0..w {
            let cx = x as f64 + 0.5;
            let coverage = if in_corner_box(x, y) {
                let mut inside_count = 0u32;
                for &oy in &SUBSAMPLES {
                    let py = y as f64 + oy;
                    for &ox in &SUBSAMPLES {
                        if point_inside(x as f64 + ox, py) {
                            inside_count += 1;
                        }
                    }
                }
                inside_count as f64 / 16.0
            } else {
                1.0
            };

            if coverage <= 0.0 {
                continue;
            }

            let color_idx = match visual.edge {
                DockEdge::Left | DockEdge::Right => ((y * colors.len()) / h).min(colors.len() - 1),
                DockEdge::Top => ((x * colors.len()) / w).min(colors.len() - 1),
            };
            // Draw the 1px screen-inner edge and caps with `border_rgb`, filling the interior
            // with each band's note titlebar (`headerBg`) color.
            let (r, g, b) = if inner_edge_distance(cx, cy) < 1.0 {
                (
                    visual.border_rgb.0 as f64,
                    visual.border_rgb.1 as f64,
                    visual.border_rgb.2 as f64,
                )
            } else {
                (
                    colors[color_idx].0 as f64,
                    colors[color_idx].1 as f64,
                    colors[color_idx].2 as f64,
                )
            };

            let alpha_u8 = (coverage * 255.0).round().clamp(0.0, 255.0) as u8;
            let alpha_norm = alpha_u8 as f64 / 255.0;
            let idx = (y * w + x) * 4;
            buffer[idx] = (b * alpha_norm).round().clamp(0.0, 255.0) as u8;
            buffer[idx + 1] = (g * alpha_norm).round().clamp(0.0, 255.0) as u8;
            buffer[idx + 2] = (r * alpha_norm).round().clamp(0.0, 255.0) as u8;
            buffer[idx + 3] = alpha_u8;
        }
    }

    buffer
}

/// Toggles whether a visible top-level window can receive passive OS focus/activation
/// (used on Windows in Strip docked-hidden mode so minimizing other windows never steals
/// activation onto the edge strip and falsely expands it).
pub fn set_window_no_activate(window: &WebviewWindow, no_activate: bool) {
    #[cfg(target_os = "windows")]
    windows::set_window_no_activate(window, no_activate);

    #[cfg(target_os = "macos")]
    macos::set_window_no_activate(window, no_activate);

    #[cfg(target_os = "linux")]
    linux::set_window_no_activate(window, no_activate);
}

/// Returns true when a fullscreen application, D3D game, or presentation mode is currently active
/// so background topmost healing avoids interrupting fullscreen playback.
pub fn is_fullscreen_app_active() -> bool {
    #[cfg(target_os = "windows")]
    {
        return windows::is_fullscreen_app_active();
    }
    #[cfg(target_os = "macos")]
    {
        return macos::is_fullscreen_app_active();
    }
    #[cfg(target_os = "linux")]
    {
        return linux::is_fullscreen_app_active();
    }
    #[allow(unreachable_code)]
    false
}

/// Reasserts `HWND_TOPMOST` without activating or stealing focus when a visible window has lost
/// topmost status or drifted behind non-topmost windows. Returns true if reasserted.
pub fn ensure_window_topmost_no_activate(window: &WebviewWindow) -> bool {
    #[cfg(target_os = "windows")]
    {
        return windows::ensure_window_topmost_no_activate(window);
    }
    #[cfg(target_os = "macos")]
    {
        return macos::ensure_window_topmost_no_activate(window);
    }
    #[cfg(target_os = "linux")]
    {
        return linux::ensure_window_topmost_no_activate(window);
    }
    #[allow(unreachable_code)]
    false
}

/// Reasserts `HWND_TOPMOST` without activating on a native Tag-mode edge handle window if needed.
pub fn ensure_dock_handle_topmost(app: &AppHandle, key: &str) {
    #[cfg(target_os = "windows")]
    windows::ensure_dock_handle_topmost(app, key);

    #[cfg(target_os = "macos")]
    macos::ensure_dock_handle_topmost(app, key);

    #[cfg(target_os = "linux")]
    linux::ensure_dock_handle_topmost(app, key);
}

/// Shows a window without activating or stealing keyboard focus where supported.
pub fn show_window_no_activate(window: &WebviewWindow) {
    #[cfg(target_os = "windows")]
    windows::show_window_no_activate(window);

    #[cfg(target_os = "macos")]
    macos::show_window_no_activate(window);

    #[cfg(target_os = "linux")]
    linux::show_window_no_activate(window);
}

/// Same as `show_window_no_activate`, for callers already running on the main UI thread.
#[allow(dead_code)]
pub fn show_window_no_activate_on_main_thread(window: &WebviewWindow) {
    #[cfg(target_os = "windows")]
    windows::show_window_no_activate_sync(window);

    #[cfg(target_os = "macos")]
    macos::show_window_no_activate(window);

    #[cfg(target_os = "linux")]
    linux::show_window_no_activate(window);
}

/// Shows a topmost popup window without stealing focus and unconditionally reasserts topmost
/// Z-order, for callers already running on the main UI thread.
pub fn show_topmost_window_no_activate_on_main_thread(window: &WebviewWindow) {
    #[cfg(target_os = "windows")]
    windows::show_topmost_window_no_activate_sync(window);

    #[cfg(target_os = "macos")]
    macos::show_topmost_window_no_activate(window);

    #[cfg(target_os = "linux")]
    linux::show_topmost_window_no_activate(window);
}

/// Unconditionally reasserts topmost Z-order without stealing focus, for callers already running
/// on the main UI thread.
pub fn raise_window_topmost_on_main_thread(window: &WebviewWindow) {
    #[cfg(target_os = "windows")]
    windows::raise_window_topmost_sync(window);

    #[cfg(target_os = "macos")]
    macos::raise_window_topmost(window);

    #[cfg(target_os = "linux")]
    linux::raise_window_topmost(window);
}

/// Hides a window reliably across platforms, syncing framework state and native visibility.
pub fn hide_window(window: &WebviewWindow) {
    hide_native_tooltip_for_owner(window.label());

    #[cfg(target_os = "windows")]
    windows::hide_window(window);

    #[cfg(target_os = "macos")]
    macos::hide_window(window);

    #[cfg(target_os = "linux")]
    linux::hide_window(window);
}

/// Returns true if the primary mouse button is currently held down (used to avoid
/// triggering edge auto-dock or auto-hide mid-drag during OS modal move/resize loops).
pub fn is_primary_mouse_down() -> bool {
    #[cfg(target_os = "windows")]
    {
        return windows::is_primary_mouse_down();
    }
    #[cfg(target_os = "macos")]
    {
        return macos::is_primary_mouse_down();
    }
    #[cfg(target_os = "linux")]
    {
        return linux::is_primary_mouse_down();
    }
    #[allow(unreachable_code)]
    false
}

/// Returns true if a Shift key is currently held down (used at startup to manually enter Safe Mode).
pub fn is_shift_key_down() -> bool {
    #[cfg(target_os = "windows")]
    {
        return windows::is_shift_key_down();
    }
    #[cfg(target_os = "macos")]
    {
        return macos::is_shift_key_down();
    }
    #[cfg(target_os = "linux")]
    {
        return linux::is_shift_key_down();
    }
    #[allow(unreachable_code)]
    false
}

/// Displays a native modal fatal error dialog (Windows MessageBoxW) or prints to stderr on
/// non-Windows platforms when the app cannot initialize WebView2 / Tauri runtime.
pub fn show_fatal_error_dialog(title: &str, message: &str) {
    #[cfg(target_os = "windows")]
    windows::show_fatal_error_dialog(title, message);

    #[cfg(target_os = "macos")]
    macos::show_fatal_error_dialog(title, message);

    #[cfg(target_os = "linux")]
    linux::show_fatal_error_dialog(title, message);
}

/// Opens an external HTTP/HTTPS URL in the user's default browser.
/// Strictly validates the URL scheme (case-insensitive) to prevent arbitrary local protocol or file execution.
pub fn open_external_url(url: &str) -> Result<(), String> {
    let trimmed = url.trim();
    let lower = trimmed.to_ascii_lowercase();
    if !(lower.starts_with("https://") || lower.starts_with("http://")) {
        return Err("Only http:// and https:// URLs are allowed".to_string());
    }
    if trimmed.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err("URL contains invalid control or whitespace characters".to_string());
    }

    #[cfg(target_os = "windows")]
    {
        return windows::open_external_url(trimmed);
    }
    #[cfg(target_os = "macos")]
    {
        return macos::open_external_url(trimmed);
    }
    #[cfg(target_os = "linux")]
    {
        return linux::open_external_url(trimmed);
    }
    #[allow(unreachable_code)]
    Err("Unsupported platform".to_string())
}

/// Opens a local file/directory path with the system default file manager.
pub fn open_path(path: &Path) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        return windows::open_path(path);
    }
    #[cfg(target_os = "macos")]
    {
        return macos::open_path(path);
    }
    #[cfg(target_os = "linux")]
    {
        return linux::open_path(path);
    }
    #[allow(unreachable_code)]
    Err("Unsupported platform".to_string())
}

pub fn reveal_file_in_folder(path: &Path) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        return windows::reveal_file_in_folder(path);
    }
    #[cfg(target_os = "macos")]
    {
        return macos::reveal_file_in_folder(path);
    }
    #[cfg(target_os = "linux")]
    {
        return linux::reveal_file_in_folder(path);
    }
    #[allow(unreachable_code)]
    Err("Unsupported platform".to_string())
}

#[derive(Debug, Clone, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MarkdownFileAssocStatus {
    pub supported: bool,
    pub is_default: bool,
    pub current_handler: Option<String>,
    pub can_set_directly: bool,
    pub deep_link_supported: bool,
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SetDefaultMarkdownResult {
    pub status: MarkdownFileAssocStatus,
    pub opened_system_settings: bool,
}

pub fn get_markdown_file_assoc_status() -> MarkdownFileAssocStatus {
    #[cfg(target_os = "windows")]
    {
        return windows::get_markdown_file_assoc_status();
    }
    #[cfg(target_os = "macos")]
    {
        return macos::get_markdown_file_assoc_status();
    }
    #[cfg(target_os = "linux")]
    {
        return linux::get_markdown_file_assoc_status();
    }
    #[allow(unreachable_code)]
    MarkdownFileAssocStatus::default()
}

pub fn set_default_markdown_handler() -> Result<SetDefaultMarkdownResult, String> {
    #[cfg(target_os = "windows")]
    {
        return windows::set_default_markdown_handler();
    }
    #[cfg(target_os = "macos")]
    {
        return macos::set_default_markdown_handler();
    }
    #[cfg(target_os = "linux")]
    {
        return linux::set_default_markdown_handler();
    }
    #[allow(unreachable_code)]
    Ok(SetDefaultMarkdownResult {
        status: MarkdownFileAssocStatus::default(),
        opened_system_settings: false,
    })
}

pub fn open_system_default_apps_settings() -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        return windows::open_system_default_apps_settings();
    }
    #[cfg(target_os = "macos")]
    {
        return macos::open_system_default_apps_settings();
    }
    #[cfg(target_os = "linux")]
    {
        return linux::open_system_default_apps_settings();
    }
    #[allow(unreachable_code)]
    Ok(())
}

pub fn register_markdown_file_association() -> Result<bool, String> {
    #[cfg(target_os = "windows")]
    {
        return windows::register_markdown_file_association();
    }
    #[cfg(target_os = "macos")]
    {
        return macos::register_markdown_file_association();
    }
    #[cfg(target_os = "linux")]
    {
        return linux::register_markdown_file_association();
    }
    #[allow(unreachable_code)]
    Ok(false)
}

/// Returns true when running as a packaged Microsoft Store (MSIX) app on Windows.
pub fn is_packaged_msix() -> bool {
    #[cfg(target_os = "windows")]
    {
        return windows::is_packaged_msix();
    }
    #[cfg(target_os = "macos")]
    {
        return macos::is_packaged_msix();
    }
    #[cfg(target_os = "linux")]
    {
        return linux::is_packaged_msix();
    }
    #[allow(unreachable_code)]
    false
}

/// Returns a sanitized OS major/build version token matching `^[a-z0-9_.-]{1,48}$`
/// (e.g. `windows_11_26100` or `windows_10_19045`).
pub fn os_version_string() -> String {
    #[cfg(target_os = "windows")]
    {
        return windows::os_version_string();
    }
    #[cfg(target_os = "macos")]
    {
        return macos::os_version_string();
    }
    #[cfg(target_os = "linux")]
    {
        return linux::os_version_string();
    }
    #[allow(unreachable_code)]
    "unknown".to_string()
}

/// Opens the OS "startup apps" settings page where supported.
pub fn open_system_startup_settings() -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        return windows::open_system_startup_settings();
    }
    #[cfg(target_os = "macos")]
    {
        return macos::open_system_startup_settings();
    }
    #[cfg(target_os = "linux")]
    {
        return linux::open_system_startup_settings();
    }
    #[allow(unreachable_code)]
    Ok(())
}

/// Opens the Microsoft Store product page for DayNote where supported.
pub fn open_microsoft_store_page() -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        return windows::open_microsoft_store_page();
    }
    #[cfg(target_os = "macos")]
    {
        return macos::open_microsoft_store_page();
    }
    #[cfg(target_os = "linux")]
    {
        return linux::open_microsoft_store_page();
    }
    #[allow(unreachable_code)]
    Ok(())
}

pub fn detect_system_language_is_chinese() -> bool {
    #[cfg(target_os = "windows")]
    {
        windows::detect_system_language_is_chinese()
    }
    #[cfg(target_os = "macos")]
    {
        macos::detect_system_language_is_chinese()
    }
    #[cfg(target_os = "linux")]
    {
        linux::detect_system_language_is_chinese()
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pixel_at(buf: &[u8], width: usize, x: usize, y: usize) -> [u8; 4] {
        let idx = (y * width + x) * 4;
        [buf[idx], buf[idx + 1], buf[idx + 2], buf[idx + 3]]
    }

    #[test]
    fn right_edge_handle_rounds_inner_corners_keeps_outer_edge_flush_and_premultiplies() {
        let visual = DockHandleVisual {
            x: 1914,
            y: 200,
            width: 6,
            height: 52,
            edge: DockEdge::Right,
            corner_radius_px: 4,
            colors_rgb: vec![(0xF5, 0xED, 0xC0)],
            border_rgb: (0xE7, 0xDD, 0xB0),
        };
        let buf = render_dock_handle_bgra(&visual);
        assert_eq!(buf.len(), 6 * 52 * 4);

        // Screen-inner corners (top-left, bottom-left) are rounded out (transparent).
        assert_eq!(pixel_at(&buf, 6, 0, 0)[3], 0);
        assert_eq!(pixel_at(&buf, 6, 0, 51)[3], 0);

        // Screen-outer corners (top-right, bottom-right) stay 100% flush opaque with border cap.
        assert_eq!(pixel_at(&buf, 6, 5, 0), [0xB0, 0xDD, 0xE7, 255]);
        assert_eq!(pixel_at(&buf, 6, 5, 51), [0xB0, 0xDD, 0xE7, 255]);

        // Middle outer pixel keeps pure headerBg RGB (stored as BGRA); inner 1px edge uses border_rgb.
        let outer_mid = pixel_at(&buf, 6, 5, 26);
        assert_eq!(outer_mid, [0xC0, 0xED, 0xF5, 255]);
        let inner_mid = pixel_at(&buf, 6, 0, 26);
        assert_eq!(inner_mid, [0xB0, 0xDD, 0xE7, 255]);

        // Every pixel obeys premultiplied alpha invariant (B, G, R <= A).
        for px in buf.chunks_exact(4) {
            assert!(px[0] <= px[3] && px[1] <= px[3] && px[2] <= px[3]);
        }
    }

    #[test]
    fn left_and_top_edge_handles_render_multicolor_stripes_and_correct_inner_corners() {
        // Left edge: vertical stripes along height, inner corners are top-right & bottom-right.
        let left = DockHandleVisual {
            x: 0,
            y: 100,
            width: 4,
            height: 40,
            edge: DockEdge::Left,
            corner_radius_px: 4,
            colors_rgb: vec![(0xF5, 0xED, 0xC0), (0xC9, 0xEB, 0xD9)],
            border_rgb: (0xE7, 0xDD, 0xB0),
        };
        let left_buf = render_dock_handle_bgra(&left);
        assert_eq!(pixel_at(&left_buf, 4, 0, 0)[3], 255); // outer top-left flush
        assert_eq!(pixel_at(&left_buf, 4, 0, 39)[3], 255); // outer bottom-left flush
        assert_eq!(pixel_at(&left_buf, 4, 3, 0)[3], 0); // inner top-right rounded
        assert_eq!(pixel_at(&left_buf, 4, 3, 39)[3], 0); // inner bottom-right rounded
        // Top half yellow headerBg, bottom half mint headerBg (on outer column x=0 without border).
        assert_eq!(pixel_at(&left_buf, 4, 0, 10), [0xC0, 0xED, 0xF5, 255]);
        assert_eq!(pixel_at(&left_buf, 4, 0, 30), [0xD9, 0xEB, 0xC9, 255]);
        // Inner edge x=3 uses border_rgb.
        assert_eq!(pixel_at(&left_buf, 4, 3, 20), [0xB0, 0xDD, 0xE7, 255]);

        // Top edge: horizontal stripes along width, inner corners are bottom-left & bottom-right.
        let top = DockHandleVisual {
            x: 400,
            y: 0,
            width: 40,
            height: 4,
            edge: DockEdge::Top,
            corner_radius_px: 4,
            colors_rgb: vec![(0xF8, 0xCE, 0xDD), (0xCA, 0xE5, 0xFC)],
            border_rgb: (0xEC, 0xB0, 0xC6),
        };
        let top_buf = render_dock_handle_bgra(&top);
        assert_eq!(pixel_at(&top_buf, 40, 0, 0)[3], 255); // outer top-left flush
        assert_eq!(pixel_at(&top_buf, 40, 39, 0)[3], 255); // outer top-right flush
        assert_eq!(pixel_at(&top_buf, 40, 0, 3)[3], 0); // inner bottom-left rounded
        assert_eq!(pixel_at(&top_buf, 40, 39, 3)[3], 0); // inner bottom-right rounded
        // Left half pink headerBg, right half sky headerBg (on outer row y=0 without border).
        assert_eq!(pixel_at(&top_buf, 40, 10, 0), [0xDD, 0xCE, 0xF8, 255]);
        assert_eq!(pixel_at(&top_buf, 40, 30, 0), [0xFC, 0xE5, 0xCA, 255]);
        // Inner edge y=3 uses border_rgb.
        assert_eq!(pixel_at(&top_buf, 40, 20, 3), [0xC6, 0xB0, 0xEC, 255]);
    }

    #[test]
    fn tooltip_position_defaults_below_and_flips_above_near_bottom() {
        // Normal middle position: bottom-preferred places 6px below window bottom.
        let (x, y) = compute_native_tooltip_position(
            500,
            24,
            200,
            244,
            100,
            28,
            0,
            0,
            1920,
            1040,
            1.0,
            NativeTooltipAlign::Center,
            NativeTooltipSide::Bottom,
        );
        assert_eq!(x, 462);
        assert_eq!(y, 250);

        // Near bottom of work area: flips above window top (`win_top - tip_h - gap`).
        let (x2, y2) = compute_native_tooltip_position(
            500,
            24,
            990,
            1034,
            100,
            28,
            0,
            0,
            1920,
            1040,
            1.0,
            NativeTooltipAlign::Center,
            NativeTooltipSide::Left,
        );
        assert_eq!(x2, 462);
        assert_eq!(y2, 990 - 28 - 6);
    }

    #[test]
    fn tooltip_position_respects_top_preference_and_flips_below_near_top() {
        // Enough room above: places above window top.
        let (_, y_above) = compute_native_tooltip_position(
            400,
            24,
            200,
            244,
            80,
            26,
            0,
            0,
            1920,
            1040,
            1.0,
            NativeTooltipAlign::Center,
            NativeTooltipSide::Top,
        );
        assert_eq!(y_above, 200 - 26 - 6);

        // Too close to top edge: flips below window bottom.
        let (_, y_flipped) = compute_native_tooltip_position(
            400,
            24,
            10,
            54,
            80,
            26,
            0,
            0,
            1920,
            1040,
            1.0,
            NativeTooltipAlign::Center,
            NativeTooltipSide::Top,
        );
        assert_eq!(y_flipped, 54 + 6);
    }

    #[test]
    fn tooltip_position_aligns_start_center_end_and_clamps_horizontally() {
        let (x_start, _) = compute_native_tooltip_position(
            500,
            24,
            200,
            244,
            100,
            28,
            0,
            0,
            1920,
            1040,
            1.0,
            NativeTooltipAlign::Start,
            NativeTooltipSide::Bottom,
        );
        assert_eq!(x_start, 500);

        let (x_end, _) = compute_native_tooltip_position(
            500,
            24,
            200,
            244,
            100,
            28,
            0,
            0,
            1920,
            1040,
            1.0,
            NativeTooltipAlign::End,
            NativeTooltipSide::Bottom,
        );
        assert_eq!(x_end, 424);

        // Clamp left edge with 6px * scale margin (scale 1.5 -> 9px).
        let (x_left_clamped, _) = compute_native_tooltip_position(
            2,
            20,
            200,
            244,
            120,
            36,
            0,
            0,
            1920,
            1040,
            1.5,
            NativeTooltipAlign::Center,
            NativeTooltipSide::Bottom,
        );
        assert_eq!(x_left_clamped, 9);

        // Clamp right edge with 9px margin.
        let (x_right_clamped, _) = compute_native_tooltip_position(
            1900,
            20,
            200,
            244,
            120,
            36,
            0,
            0,
            1920,
            1040,
            1.5,
            NativeTooltipAlign::Start,
            NativeTooltipSide::Bottom,
        );
        assert_eq!(x_right_clamped, 1920 - 120 - 9);
    }

    #[test]
    fn tooltip_background_and_alpha_recovery_handles_corners_border_badge_and_premultiply() {
        let w = 80;
        let h = 28;
        let badge = TooltipBadgeRect {
            x: 48,
            y: 5,
            width: 24,
            height: 18,
            radius: 4.0,
        };
        let (mut buf, alpha_mask) = render_native_tooltip_background(w, h, 8.0, Some(badge));
        assert_eq!(buf.len(), w * h * 4);
        assert_eq!(alpha_mask.len(), w * h);

        // Four outer corners are outside the 8px rounded rect -> transparent.
        assert_eq!(alpha_mask[0], 0);
        assert_eq!(alpha_mask[w - 1], 0);
        assert_eq!(alpha_mask[(h - 1) * w], 0);
        assert_eq!(alpha_mask[(h - 1) * w + (w - 1)], 0);

        // Interior has target opacity 242 (~95%).
        assert_eq!(alpha_mask[14 * w + 20], 242);

        // Border pixel at top-center is brighter than plain interior background.
        let border_px = pixel_at(&buf, w, 40, 0);
        let interior_px = pixel_at(&buf, w, 20, 14);
        assert!(border_px[2] > interior_px[2] && border_px[1] > interior_px[1]);

        // Shortcut badge interior is brighter than plain interior background.
        let badge_px = pixel_at(&buf, w, 60, 14);
        assert!(badge_px[2] > interior_px[2] && badge_px[1] > interior_px[1]);

        // Simulate GDI DrawTextW writing crisp white text `#FBF7EC` while clearing alpha to 0.
        let text_idx = (14 * w + 20) * 4;
        buf[text_idx] = 0xEC;
        buf[text_idx + 1] = 0xF7;
        buf[text_idx + 2] = 0xFB;
        buf[text_idx + 3] = 0;

        apply_alpha_mask_and_premultiply(&mut buf, &alpha_mask);

        // Text pixel alpha is restored to 242 and premultiplied accurately.
        let recovered = pixel_at(&buf, w, 20, 14);
        assert_eq!(recovered[3], 242);
        assert_eq!(recovered[0], ((0xECu16 * 242 + 127) / 255) as u8);
        assert_eq!(recovered[1], ((0xF7u16 * 242 + 127) / 255) as u8);
        assert_eq!(recovered[2], ((0xFBu16 * 242 + 127) / 255) as u8);

        // Every pixel strictly satisfies premultiplied alpha invariant (B, G, R <= A).
        for px in buf.chunks_exact(4) {
            assert!(px[0] <= px[3] && px[1] <= px[3] && px[2] <= px[3]);
        }
    }
}
