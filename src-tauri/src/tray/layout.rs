use crate::dock::RectPx;

use super::state::TrayNoteStatus;
use super::{TRAY_MENU_BASE_HEIGHT, TRAY_MENU_MAX_HEIGHT};

const NOTE_ITEM_HEIGHT: f64 = 30.0;
const TRAY_PREVIEW_GAP_LOGICAL: f64 = 8.0;

pub fn resolve_tray_note_status(visible: bool, has_dock_edge: bool) -> TrayNoteStatus {
    if !visible {
        TrayNoteStatus::Hidden
    } else if has_dock_edge {
        TrayNoteStatus::Docked
    } else {
        TrayNoteStatus::Desktop
    }
}

pub fn compute_tray_menu_height(total_notes: usize) -> f64 {
    if total_notes == 0 {
        return TRAY_MENU_BASE_HEIGHT;
    }
    let extra = NOTE_ITEM_HEIGHT * total_notes.min(7) as f64;
    (TRAY_MENU_BASE_HEIGHT + extra).min(TRAY_MENU_MAX_HEIGHT)
}

pub fn build_preview(content: &str) -> String {
    content
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .take(6)
        .collect::<Vec<_>>()
        .join("\n")
}

/// Computes the physical top-left position for the side preview window next to `tray-menu`,
/// accounting for optional transparent outer shadow padding (`shadow_pad_logical`) so the
/// visual card edges sit at an exact 8 logical pixel gap from `tray-menu` and 4px inside `work_area`.
#[allow(clippy::too_many_arguments)]
pub fn compute_tray_preview_position_with_pad(
    tray_rect: RectPx,
    work_area: RectPx,
    anchor_offset_y_logical: f64,
    preview_width_logical: f64,
    preview_height_logical: f64,
    scale: f64,
    shadow_pad_logical: f64,
) -> (i32, i32) {
    let scale = if scale.is_finite() && scale > 0.1 {
        scale
    } else {
        1.0
    };
    let pad = if shadow_pad_logical.is_finite() && shadow_pad_logical > 0.0 {
        shadow_pad_logical
    } else {
        0.0
    };
    let preview_w = preview_width_logical * scale;
    let preview_h = preview_height_logical * scale;
    let gap = (TRAY_PREVIEW_GAP_LOGICAL - 2.0 * pad) * scale;
    let edge_margin = (4.0 - pad) * scale;

    let work_left = work_area.x as f64;
    let work_top = work_area.y as f64;
    let work_right = work_area.right() as f64;
    let work_bottom = work_area.bottom() as f64;

    let min_x = work_left + edge_margin;
    let max_x = (work_right - preview_w - edge_margin).max(min_x);
    let left_x = tray_rect.x as f64 - gap - preview_w;
    let right_x = tray_rect.right() as f64 + gap;

    let x = if left_x >= min_x {
        left_x
    } else if right_x + preview_w <= work_right - edge_margin {
        right_x
    } else {
        left_x.clamp(min_x, max_x)
    };

    let safe_offset = if anchor_offset_y_logical.is_finite() {
        anchor_offset_y_logical
    } else {
        0.0
    };
    let raw_y = tray_rect.y as f64 + safe_offset * scale - (16.0 + pad) * scale;
    let min_y = work_top + edge_margin;
    let max_y = (work_bottom - preview_h - edge_margin).max(min_y);
    let y = raw_y.clamp(min_y, max_y);

    (x.round() as i32, y.round() as i32)
}

/// Computes the physical top-left position for the side preview window next to `tray-menu`.
/// Prefers placing the preview 8 logical pixels to the left of `tray-menu`, flipping to the
/// right side when space on the left is insufficient, while staying clamped within `work_area`.
#[cfg_attr(not(test), allow(dead_code))]
pub fn compute_tray_preview_position(
    tray_rect: RectPx,
    work_area: RectPx,
    anchor_offset_y_logical: f64,
    preview_width_logical: f64,
    preview_height_logical: f64,
    scale: f64,
) -> (i32, i32) {
    compute_tray_preview_position_with_pad(
        tray_rect,
        work_area,
        anchor_offset_y_logical,
        preview_width_logical,
        preview_height_logical,
        scale,
        0.0,
    )
}

/// Computes the physical top-left position for the tray popup so its visual card appears next
/// to the tray icon (8px gap) and stays inside `work_area` (4px visual margin) even when the
/// outer window includes transparent CSS shadow padding (`shadow_pad_logical`).
#[allow(clippy::too_many_arguments)]
pub fn compute_tray_menu_position_with_pad(
    tray_x: f64,
    tray_y: f64,
    tray_width: f64,
    tray_height: f64,
    work_area: RectPx,
    window_width_logical: f64,
    window_height_logical: f64,
    scale: f64,
    shadow_pad_logical: f64,
) -> (i32, i32) {
    let scale = if scale.is_finite() && scale > 0.1 {
        scale
    } else {
        1.0
    };
    let pad = if shadow_pad_logical.is_finite() && shadow_pad_logical > 0.0 {
        shadow_pad_logical
    } else {
        0.0
    };
    let window_w = window_width_logical * scale;
    let window_h = window_height_logical * scale;
    let work_left = work_area.x as f64;
    let work_top = work_area.y as f64;
    let work_right = work_area.right() as f64;
    let work_bottom = work_area.bottom() as f64;
    let edge_margin = (4.0 - pad) * scale;
    let gap = (8.0 - pad) * scale;

    let has_rect = tray_width > 0.0 && tray_height > 0.0;
    let anchor_x = if has_rect {
        tray_x + tray_width / 2.0
    } else {
        tray_x
    };
    let icon_top = tray_y;
    let icon_bottom = if has_rect { tray_y + tray_height } else { tray_y };

    let min_x = work_left + edge_margin;
    let max_x = (work_right - window_w - edge_margin).max(min_x);
    let x = (anchor_x - window_w / 2.0).clamp(min_x, max_x);

    let min_y = work_top + edge_margin;
    let max_y = (work_bottom - window_h - edge_margin).max(min_y);
    let mut y = icon_top - window_h - gap;
    if y < min_y {
        let below = icon_bottom + gap;
        if below <= max_y {
            y = below;
        } else {
            y = icon_top - window_h - gap;
        }
    }
    let y = y.clamp(min_y, max_y);
    (x.round() as i32, y.round() as i32)
}

/// Computes the physical top-left position for the tray popup so it appears next to the tray
/// icon (above the taskbar by default) while staying fully inside the monitor work area.
#[cfg_attr(not(test), allow(dead_code))]
#[allow(clippy::too_many_arguments)]
pub fn compute_tray_menu_position(
    tray_x: f64,
    tray_y: f64,
    tray_width: f64,
    tray_height: f64,
    work_area: RectPx,
    window_width_logical: f64,
    window_height_logical: f64,
    scale: f64,
) -> (i32, i32) {
    compute_tray_menu_position_with_pad(
        tray_x,
        tray_y,
        tray_width,
        tray_height,
        work_area,
        window_width_logical,
        window_height_logical,
        scale,
        0.0,
    )
}
