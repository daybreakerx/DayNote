use daynote_core::DockEdge;

use super::{DockHandleVisual, NativeTooltipAlign, NativeTooltipSide};

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct TooltipBadgeRect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub radius: f64,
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
