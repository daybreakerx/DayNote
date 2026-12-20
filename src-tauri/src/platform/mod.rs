use std::path::Path;

use daynote_core::DockEdge;
use tauri::{AppHandle, WebviewWindow};

#[cfg(target_os = "windows")]
mod windows;

#[cfg(target_os = "macos")]
mod macos;

#[cfg(target_os = "linux")]
mod linux;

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

/// Renders a 32-bit premultiplied BGRA top-down pixel buffer for a docked bookmark handle.
///
/// Only the two screen-inner corners are anti-aliased and rounded with `corner_radius_px`;
/// the screen-outer edge stays 100% flush flat. Multi-color tabs render as vertical stripes
/// on Left/Right edges and horizontal stripes on the Top edge, with a subtle dark 1px hairline
/// along the screen-inner perimeter so light handles remain crisp against bright backgrounds.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub(crate) fn render_dock_handle_bgra(visual: &DockHandleVisual) -> Vec<u8> {
    const FALLBACK_COLOR: (u8, u8, u8) = (0xE8, 0xBC, 0x52);
    const HAIRLINE_DARKEN: f64 = 0.14;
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
            let (mut r, mut g, mut b) = (
                colors[color_idx].0 as f64,
                colors[color_idx].1 as f64,
                colors[color_idx].2 as f64,
            );

            // Subtle dark 1px hairline along the screen-inner boundary.
            if inner_edge_distance(cx, cy) < 1.0 {
                let scale = 1.0 - HAIRLINE_DARKEN;
                r *= scale;
                g *= scale;
                b *= scale;
            }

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

/// Shows a window without activating or stealing keyboard focus where supported.
pub fn show_window_no_activate(window: &WebviewWindow) {
    #[cfg(target_os = "windows")]
    windows::show_window_no_activate(window);

    #[cfg(target_os = "macos")]
    macos::show_window_no_activate(window);

    #[cfg(target_os = "linux")]
    linux::show_window_no_activate(window);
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
            colors_rgb: vec![(0xE8, 0xBC, 0x52)],
        };
        let buf = render_dock_handle_bgra(&visual);
        assert_eq!(buf.len(), 6 * 52 * 4);

        // Screen-inner corners (top-left, bottom-left) are rounded out (transparent).
        assert_eq!(pixel_at(&buf, 6, 0, 0)[3], 0);
        assert_eq!(pixel_at(&buf, 6, 0, 51)[3], 0);

        // Screen-outer corners (top-right, bottom-right) stay 100% flush opaque.
        assert_eq!(pixel_at(&buf, 6, 5, 0)[3], 255);
        assert_eq!(pixel_at(&buf, 6, 5, 51)[3], 255);

        // Middle outer pixel keeps pure RGB (stored as BGRA); inner 1px edge has dark hairline.
        let outer_mid = pixel_at(&buf, 6, 5, 26);
        assert_eq!(outer_mid, [0x52, 0xBC, 0xE8, 255]);
        let inner_mid = pixel_at(&buf, 6, 0, 26);
        assert_eq!(inner_mid[3], 255);
        assert!(inner_mid[2] < outer_mid[2]);
        assert!(inner_mid[1] < outer_mid[1]);
        assert!(inner_mid[0] < outer_mid[0]);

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
            colors_rgb: vec![(0xE8, 0xBC, 0x52), (0x4B, 0xBF, 0x8B)],
        };
        let left_buf = render_dock_handle_bgra(&left);
        assert_eq!(pixel_at(&left_buf, 4, 0, 0)[3], 255); // outer top-left flush
        assert_eq!(pixel_at(&left_buf, 4, 0, 39)[3], 255); // outer bottom-left flush
        assert_eq!(pixel_at(&left_buf, 4, 3, 0)[3], 0); // inner top-right rounded
        assert_eq!(pixel_at(&left_buf, 4, 3, 39)[3], 0); // inner bottom-right rounded
        // Top half yellow, bottom half mint (on outer column x=0 without hairline).
        assert_eq!(pixel_at(&left_buf, 4, 0, 10), [0x52, 0xBC, 0xE8, 255]);
        assert_eq!(pixel_at(&left_buf, 4, 0, 30), [0x8B, 0xBF, 0x4B, 255]);

        // Top edge: horizontal stripes along width, inner corners are bottom-left & bottom-right.
        let top = DockHandleVisual {
            x: 400,
            y: 0,
            width: 40,
            height: 4,
            edge: DockEdge::Top,
            corner_radius_px: 4,
            colors_rgb: vec![(0xEC, 0x7F, 0xA8), (0x54, 0xA7, 0xEC)],
        };
        let top_buf = render_dock_handle_bgra(&top);
        assert_eq!(pixel_at(&top_buf, 40, 0, 0)[3], 255); // outer top-left flush
        assert_eq!(pixel_at(&top_buf, 40, 39, 0)[3], 255); // outer top-right flush
        assert_eq!(pixel_at(&top_buf, 40, 0, 3)[3], 0); // inner bottom-left rounded
        assert_eq!(pixel_at(&top_buf, 40, 39, 3)[3], 0); // inner bottom-right rounded
        // Left half pink, right half sky (on outer row y=0 without hairline).
        assert_eq!(pixel_at(&top_buf, 40, 10, 0), [0xA8, 0x7F, 0xEC, 255]);
        assert_eq!(pixel_at(&top_buf, 40, 30, 0), [0xEC, 0xA7, 0x54, 255]);
    }
}
