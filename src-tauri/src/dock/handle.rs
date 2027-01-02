use std::collections::HashMap;
use std::time::{Duration, Instant};

use daynote_core::{DockEdge, NoteColor};
use tauri::{AppHandle, Emitter, Manager, WebviewWindow};

use crate::commands::AppState;
use crate::platform;
use crate::settings::DockHideMode;
use crate::windows::{WindowHost, WindowRegistry};

use super::geometry::compute_expanded_position;
use super::io::read_window_and_work_area;
use super::state::DockManager;
use super::types::{DockStatePayload, DockVisualState, RectPx};
use super::{
    DOCK_STATE_EVENT, HANDLE_STAGGER_GAP_LOGICAL, MAX_HANDLE_LENGTH_LOGICAL,
    MAX_PEEK_STRIP_LOGICAL, MIN_HANDLE_LENGTH_LOGICAL, MIN_HOVER_HIT_THICKNESS_LOGICAL,
    MIN_PEEK_STRIP_LOGICAL, POST_ANIM_IGNORE_MS, TAG_ALONG_PAD_LOGICAL,
};

/// Computes non-overlapping physical start coordinates along a docked edge for a group
/// of bookmark handles. Sorts deterministically by `(preferred_start, id)`, pushes overlapping
/// slots forward by `prev_end + gap`, and shifts overflowing tail groups back inside
/// `[work_min + margin, work_max - margin - length]`.
pub fn compute_staggered_handle_slots(
    items: &[(String, i32, i32)],
    work_bounds: (i32, i32),
    gap: i32,
) -> HashMap<String, i32> {
    let mut result = HashMap::with_capacity(items.len());
    if items.is_empty() {
        return result;
    }

    let gap = gap.max(0);
    let margin = gap;
    let (raw_min, raw_max) = work_bounds;
    let (min_bound, max_bound) = if raw_max - raw_min > margin * 2 {
        (raw_min + margin, raw_max - margin)
    } else {
        (raw_min, raw_max.max(raw_min))
    };

    let mut sorted: Vec<(&str, i32, i32)> = items
        .iter()
        .map(|(id, pref, len)| (id.as_str(), *pref, (*len).max(1)))
        .collect();
    sorted.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| a.0.cmp(b.0)));

    let mut starts: Vec<i32> = Vec::with_capacity(sorted.len());
    let mut cursor = min_bound;
    for &(_, pref, len) in &sorted {
        let max_start = (max_bound - len).max(min_bound);
        let desired = pref.clamp(min_bound, max_start);
        let start = desired.max(cursor);
        starts.push(start);
        cursor = start + len + gap;
    }

    if let Some(&last_start) = starts.last() {
        let last_len = sorted[sorted.len() - 1].2;
        if last_start + last_len > max_bound {
            let last_idx = starts.len() - 1;
            starts[last_idx] = (max_bound - last_len).max(min_bound);
            for i in (0..last_idx).rev() {
                let len = sorted[i].2;
                let max_allowed = starts[i + 1] - gap - len;
                if starts[i] > max_allowed {
                    starts[i] = max_allowed;
                }
            }
        }
    }

    for (i, &(id, _, len)) in sorted.iter().enumerate() {
        let max_start = (max_bound - len).max(min_bound);
        result.insert(id.to_string(), starts[i].clamp(min_bound, max_start));
    }

    result
}

/// Shifts a window's along-edge coordinate minimally so `[slot_start, slot_start + slot_len]`
/// fits inside `[hidden_along, hidden_along + win_span]`.
pub fn compute_minimal_hidden_along_pos(
    exp_along: i32,
    win_span: i32,
    slot_start: i32,
    slot_len: i32,
) -> i32 {
    let slot_end = slot_start + slot_len;
    if slot_start < exp_along {
        slot_start
    } else if slot_end > exp_along + win_span {
        slot_end - win_span
    } else {
        exp_along
    }
}

pub fn note_edge_rgb(color: NoteColor) -> (u8, u8, u8) {
    match color {
        NoteColor::Yellow => (0xF5, 0xED, 0xC0),
        NoteColor::Pink => (0xF8, 0xCE, 0xDD),
        NoteColor::Mint => (0xC9, 0xEB, 0xD9),
        NoteColor::Sky => (0xCA, 0xE5, 0xFC),
        NoteColor::Lavender => (0xE1, 0xD3, 0xFC),
        NoteColor::Graphite => (0x1F, 0x21, 0x25),
    }
}

pub fn note_border_rgb(color: NoteColor) -> (u8, u8, u8) {
    match color {
        NoteColor::Yellow => (0xE7, 0xDD, 0xB0),
        NoteColor::Pink => (0xEC, 0xB0, 0xC6),
        NoteColor::Mint => (0xA3, 0xD9, 0xBE),
        NoteColor::Sky => (0xA2, 0xCF, 0xF7),
        NoteColor::Lavender => (0xC6, 0xB0, 0xF5),
        NoteColor::Graphite => (0x3A, 0x3D, 0x44),
    }
}

pub fn compute_tag_handle_rect(
    work: RectPx,
    edge: DockEdge,
    slot_start: i32,
    slot_len: i32,
    thick_px: i32,
) -> RectPx {
    let thick = thick_px.max(1);
    let len = slot_len.max(1);
    match edge {
        DockEdge::Left => RectPx {
            x: work.x,
            y: slot_start,
            width: thick,
            height: len,
        },
        DockEdge::Right => RectPx {
            x: work.right() - thick,
            y: slot_start,
            width: thick,
            height: len,
        },
        DockEdge::Top => RectPx {
            x: slot_start,
            y: work.y,
            width: len,
            height: thick,
        },
    }
}

#[allow(clippy::too_many_arguments)]
pub fn build_dock_handle_visual(
    work: RectPx,
    edge: DockEdge,
    slot_start: i32,
    slot_len: i32,
    scale: f64,
    peek_logical: f64,
    colors_rgb: Vec<(u8, u8, u8)>,
    border_rgb: (u8, u8, u8),
) -> platform::DockHandleVisual {
    let safe_scale = if scale.is_finite() && scale > 0.1 {
        scale
    } else {
        1.0
    };
    let clamped_peek = peek_logical.clamp(MIN_PEEK_STRIP_LOGICAL, MAX_PEEK_STRIP_LOGICAL);
    let thick_px = (clamped_peek * safe_scale).round().max(2.0) as i32;
    let corner_radius_px = (clamped_peek.min(6.0).max(2.0) * safe_scale).round() as i32;
    let rect = compute_tag_handle_rect(work, edge, slot_start, slot_len, thick_px);
    platform::DockHandleVisual {
        x: rect.x,
        y: rect.y,
        width: rect.width,
        height: rect.height,
        edge,
        corner_radius_px,
        colors_rgb,
        border_rgb,
    }
}

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub(super) fn resolve_window_edge_colors(
    app: &AppHandle,
    window_label: &str,
) -> (Vec<(u8, u8, u8)>, (u8, u8, u8)) {
    let fallback = (
        vec![note_edge_rgb(NoteColor::Yellow)],
        note_border_rgb(NoteColor::Yellow),
    );
    let Some(host) = app
        .try_state::<WindowRegistry>()
        .and_then(|reg| reg.host_for_label(window_label))
    else {
        return fallback;
    };
    let Some(state) = app.try_state::<AppState>() else {
        return fallback;
    };
    let Ok(store) = state.store.lock() else {
        return fallback;
    };

    match host {
        WindowHost::Single(note_id) => store
            .get_note(&note_id)
            .map(|note| {
                (
                    vec![note_edge_rgb(note.meta.color)],
                    note_border_rgb(note.meta.color),
                )
            })
            .unwrap_or(fallback),
        WindowHost::Group(group_id) => {
            let Ok(group) = store.get_tab_group(&group_id) else {
                return fallback;
            };
            let Ok(notes) = store.list_notes() else {
                return fallback;
            };
            let color_map: HashMap<String, NoteColor> = notes
                .into_iter()
                .map(|n| (n.meta.id, n.meta.color))
                .collect();
            let colors: Vec<(u8, u8, u8)> = group
                .note_ids
                .iter()
                .filter_map(|id| color_map.get(id).copied().map(note_edge_rgb))
                .collect();
            let primary_color = color_map
                .get(&group.active_note_id)
                .copied()
                .or_else(|| {
                    group
                        .note_ids
                        .first()
                        .and_then(|id| color_map.get(id).copied())
                })
                .unwrap_or(NoteColor::Yellow);
            if colors.is_empty() {
                fallback
            } else {
                (colors, note_border_rgb(primary_color))
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TagClipGeometry {
    pub hidden_x: i32,
    pub hidden_y: i32,
    pub clip_rect: (i32, i32, i32, i32, i32),
    pub handle_offset: f64,
    pub handle_length: f64,
    pub handle_thickness: f64,
}

pub fn compute_tag_clip_geometry(
    exp_rect: RectPx,
    work_rect: RectPx,
    edge: DockEdge,
    slot_start: i32,
    slot_len: i32,
    scale: f64,
    peek_logical: f64,
) -> TagClipGeometry {
    let safe_scale = if scale.is_finite() && scale > 0.1 {
        scale
    } else {
        1.0
    };
    let clamped_peek = peek_logical.clamp(MIN_PEEK_STRIP_LOGICAL, MAX_PEEK_STRIP_LOGICAL);
    let thick_px = (clamped_peek * safe_scale).round().max(2.0) as i32;
    let radius_px = (clamped_peek.min(6.0).max(2.0) * safe_scale).round() as i32;
    let (exp_x, exp_y) = compute_expanded_position(exp_rect, work_rect, edge);

    let (hidden_x, hidden_y, local_along, clip_rect) = match edge {
        DockEdge::Right => {
            let hidden_y =
                compute_minimal_hidden_along_pos(exp_y, exp_rect.height, slot_start, slot_len);
            let local_y = slot_start - hidden_y;
            let clip = (
                exp_rect.width - thick_px,
                local_y,
                exp_rect.width + radius_px,
                local_y + slot_len,
                radius_px,
            );
            (exp_x, hidden_y, local_y, clip)
        }
        DockEdge::Left => {
            let hidden_y =
                compute_minimal_hidden_along_pos(exp_y, exp_rect.height, slot_start, slot_len);
            let local_y = slot_start - hidden_y;
            let clip = (-radius_px, local_y, thick_px, local_y + slot_len, radius_px);
            (exp_x, hidden_y, local_y, clip)
        }
        DockEdge::Top => {
            let hidden_x =
                compute_minimal_hidden_along_pos(exp_x, exp_rect.width, slot_start, slot_len);
            let local_x = slot_start - hidden_x;
            let clip = (local_x, -radius_px, local_x + slot_len, thick_px, radius_px);
            (hidden_x, exp_y, local_x, clip)
        }
    };

    TagClipGeometry {
        hidden_x,
        hidden_y,
        clip_rect,
        handle_offset: local_along as f64 / safe_scale,
        handle_length: slot_len as f64 / safe_scale,
        handle_thickness: clamped_peek,
    }
}

pub fn preferred_handle_slot_for_rect(
    exp_rect: RectPx,
    edge: DockEdge,
    scale: f64,
    handle_length_logical: f64,
) -> (i32, i32) {
    let safe_scale = if scale.is_finite() && scale > 0.1 {
        scale
    } else {
        1.0
    };
    let clamped_len = handle_length_logical.clamp(MIN_HANDLE_LENGTH_LOGICAL, MAX_HANDLE_LENGTH_LOGICAL);
    let desired_len = (clamped_len * safe_scale).round().max(1.0) as i32;
    match edge {
        DockEdge::Left | DockEdge::Right => {
            let slot_len = desired_len.min(exp_rect.height.max(1));
            let pref = exp_rect.y + (exp_rect.height - slot_len) / 2;
            (pref, slot_len)
        }
        DockEdge::Top => {
            let slot_len = desired_len.min(exp_rect.width.max(1));
            let pref = exp_rect.x + (exp_rect.width - slot_len) / 2;
            (pref, slot_len)
        }
    }
}

pub fn is_cursor_in_tag_trigger_zone(
    cx: f64,
    cy: f64,
    slot_start: i32,
    slot_len: i32,
    work: RectPx,
    edge: DockEdge,
    scale: f64,
    peek_strip_logical: f64,
) -> bool {
    let clamped_peek = peek_strip_logical.clamp(MIN_PEEK_STRIP_LOGICAL, MAX_PEEK_STRIP_LOGICAL);
    let thickness = clamped_peek.max(MIN_HOVER_HIT_THICKNESS_LOGICAL) * scale;
    let along_pad = TAG_ALONG_PAD_LOGICAL * scale;
    let outer_pad = 2.0 * scale;
    let start = slot_start as f64 - along_pad;
    let end = (slot_start + slot_len) as f64 + along_pad;

    match edge {
        DockEdge::Left => {
            cx >= work.x as f64 - outer_pad
                && cx <= work.x as f64 + thickness
                && cy >= start
                && cy <= end
        }
        DockEdge::Right => {
            cx >= work.right() as f64 - thickness
                && cx <= work.right() as f64 + outer_pad
                && cy >= start
                && cy <= end
        }
        DockEdge::Top => {
            cy >= work.y as f64 - outer_pad
                && cy <= work.y as f64 + thickness
                && cx >= start
                && cx <= end
        }
    }
}

pub(super) fn edge_group_key(edge: DockEdge) -> u8 {
    match edge {
        DockEdge::Left => 0,
        DockEdge::Right => 1,
        DockEdge::Top => 2,
    }
}


impl DockManager {
    /// Recomputes always-on auto-staggered bookmark handle slots per `(monitor_work_area, edge)`
    /// across all docked windows in `Tag` mode, and live-updates any currently hidden windows
    /// whose slot, native handle visual, position, or frontend handle metrics changed.
    pub(super) fn recompute_stagger_slots(&self, app: &AppHandle, filter_edge: Option<DockEdge>) {
        let (peek_logical, handle_length_logical, candidates) = match self.inner.lock() {
            Ok(guard) => {
                if guard.hide_mode != DockHideMode::Tag {
                    return;
                }
                let list: Vec<(
                    String,
                    DockEdge,
                    DockVisualState,
                    Option<RectPx>,
                    Option<(RectPx, f64)>,
                )> = guard
                    .windows
                    .iter()
                    .filter_map(|(label, rt)| {
                        let edge = rt.dock_edge?;
                        if !rt.revealed {
                            return None;
                        }
                        if let Some(only_edge) = filter_edge {
                            if edge != only_edge {
                                return None;
                            }
                        }
                        Some((
                            label.clone(),
                            edge,
                            rt.visual_state,
                            rt.expanded_rect,
                            rt.hidden_work_area,
                        ))
                    })
                    .collect();
                (guard.peek_strip_logical, guard.handle_length_logical, list)
            }
            Err(_) => return,
        };

        if candidates.is_empty() {
            return;
        }

        struct DockedEntry {
            window_label: String,
            #[cfg_attr(target_os = "windows", allow(dead_code))]
            win: WebviewWindow,
            #[cfg_attr(target_os = "windows", allow(dead_code))]
            win_rect: RectPx,
            exp_rect: RectPx,
            scale: f64,
            pref_start: i32,
            slot_len: i32,
            visual_state: DockVisualState,
        }

        let mut groups: HashMap<(RectPx, u8), (RectPx, DockEdge, f64, Vec<DockedEntry>)> =
            HashMap::new();

        for (window_label, edge, visual_state, saved_exp, saved_hidden_work) in candidates {
            let Some(win) = app.get_webview_window(&window_label) else {
                continue;
            };

            let (win_rect, work_rect, scale) = {
                #[cfg(target_os = "windows")]
                {
                    if visual_state == DockVisualState::Hidden {
                        if let (Some(exp), Some((work, sc))) = (saved_exp, saved_hidden_work) {
                            (exp, work, sc)
                        } else if let Some(tuple) = read_window_and_work_area(&win) {
                            tuple
                        } else {
                            continue;
                        }
                    } else if let Some(tuple) = read_window_and_work_area(&win) {
                        tuple
                    } else {
                        continue;
                    }
                }
                #[cfg(not(target_os = "windows"))]
                {
                    let _ = saved_hidden_work;
                    let Some(tuple) = read_window_and_work_area(&win) else {
                        continue;
                    };
                    tuple
                }
            };

            let base_rect = if visual_state == DockVisualState::Hidden {
                saved_exp
                    .map(|exp| RectPx {
                        x: exp.x,
                        y: exp.y,
                        width: if win_rect.width > 0 {
                            win_rect.width
                        } else {
                            exp.width
                        },
                        height: if win_rect.height > 0 {
                            win_rect.height
                        } else {
                            exp.height
                        },
                    })
                    .unwrap_or(win_rect)
            } else {
                win_rect
            };
            let (ex, ey) = compute_expanded_position(base_rect, work_rect, edge);
            let exp_rect = RectPx {
                x: ex,
                y: ey,
                width: base_rect.width,
                height: base_rect.height,
            };
            let (pref_start, slot_len) =
                preferred_handle_slot_for_rect(exp_rect, edge, scale, handle_length_logical);

            let key = (work_rect, edge_group_key(edge));
            groups
                .entry(key)
                .or_insert_with(|| (work_rect, edge, scale, Vec::new()))
                .3
                .push(DockedEntry {
                    window_label,
                    win,
                    win_rect,
                    exp_rect,
                    scale,
                    pref_start,
                    slot_len,
                    visual_state,
                });
        }

        let now = Instant::now();
        for (_key, (work_rect, edge, group_scale, entries)) in groups {
            let items: Vec<(String, i32, i32)> = entries
                .iter()
                .map(|e| (e.window_label.clone(), e.pref_start, e.slot_len))
                .collect();
            let work_bounds = match edge {
                DockEdge::Left | DockEdge::Right => (work_rect.y, work_rect.bottom()),
                DockEdge::Top => (work_rect.x, work_rect.right()),
            };
            let gap = (HANDLE_STAGGER_GAP_LOGICAL * group_scale).round() as i32;
            let slots = compute_staggered_handle_slots(&items, work_bounds, gap);

            for entry in entries {
                let Some(&slot_start) = slots.get(&entry.window_label) else {
                    continue;
                };
                let geom = compute_tag_clip_geometry(
                    entry.exp_rect,
                    work_rect,
                    edge,
                    slot_start,
                    entry.slot_len,
                    entry.scale,
                    peek_logical,
                );
                let next_metrics = (
                    geom.handle_offset,
                    geom.handle_length,
                    geom.handle_thickness,
                );

                // Resolve colors outside the DockManager mutex to preserve lock order.
                #[cfg(target_os = "windows")]
                let candidate_visual = if entry.visual_state == DockVisualState::Hidden {
                    let (colors, border_rgb) = resolve_window_edge_colors(app, &entry.window_label);
                    Some(build_dock_handle_visual(
                        work_rect,
                        edge,
                        slot_start,
                        entry.slot_len,
                        entry.scale,
                        peek_logical,
                        colors,
                        border_rgb,
                    ))
                } else {
                    None
                };
                #[cfg(not(target_os = "windows"))]
                let _ = entry.visual_state;

                let apply_info: Option<(bool, String, Option<platform::DockHandleVisual>)> =
                    if let Ok(mut guard) = self.inner.lock() {
                        if let Some(rt) = guard.windows.get_mut(&entry.window_label) {
                            if rt.dock_edge != Some(edge) {
                                None
                            } else {
                                let prev_slot = rt.handle_slot;
                                let prev_metrics = rt.handle_metrics;
                                rt.handle_slot = Some((slot_start, entry.slot_len));
                                rt.last_scale_factor = entry.scale;
                                if rt.visual_state != DockVisualState::Hidden
                                    || rt.expanded_rect.is_none()
                                {
                                    rt.expanded_rect = Some(entry.exp_rect);
                                }

                                if rt.revealed
                                    && !rt.animating
                                    && rt.visual_state == DockVisualState::Hidden
                                {
                                    rt.hidden_work_area = Some((work_rect, entry.scale));
                                    #[cfg(target_os = "windows")]
                                    {
                                        let next_visual = candidate_visual;
                                        let changed = prev_slot != Some((slot_start, entry.slot_len))
                                            || prev_metrics != Some(next_metrics)
                                            || rt.applied_handle_visual != next_visual;
                                        rt.handle_metrics = Some(next_metrics);
                                        if changed {
                                            rt.applied_handle_visual = next_visual.clone();
                                            rt.ignore_moved_until = Some(
                                                now + Duration::from_millis(POST_ANIM_IGNORE_MS),
                                            );
                                            Some((
                                                rt.auto_hide_paused,
                                                rt.active_note_id.clone(),
                                                next_visual,
                                            ))
                                        } else {
                                            None
                                        }
                                    }

                                    #[cfg(not(target_os = "windows"))]
                                    {
                                        let expected_pos = compute_hidden_position_with_peek(
                                            entry.exp_rect,
                                            work_rect,
                                            edge,
                                            entry.scale,
                                            peek_logical,
                                        );
                                        let changed = prev_slot != Some((slot_start, entry.slot_len))
                                            || prev_metrics != Some(next_metrics)
                                            || entry.win_rect.x != expected_pos.0
                                            || entry.win_rect.y != expected_pos.1;
                                        rt.handle_metrics = Some(next_metrics);
                                        if changed {
                                            rt.ignore_moved_until = Some(
                                                now + Duration::from_millis(POST_ANIM_IGNORE_MS),
                                            );
                                            Some((
                                                rt.auto_hide_paused,
                                                rt.active_note_id.clone(),
                                                None,
                                            ))
                                        } else {
                                            None
                                        }
                                    }
                                } else {
                                    None
                                }
                            }
                        } else {
                            None
                        }
                    } else {
                        None
                    };

                let Some((auto_hide_paused, active_note_id, next_visual)) = apply_info else {
                    continue;
                };

                #[cfg(target_os = "windows")]
                if let Some(visual) = next_visual {
                    platform::show_or_update_dock_handle(app, &entry.window_label, visual);
                }
                #[cfg(not(target_os = "windows"))]
                let _ = next_visual;

                let _ = app.emit_to(
                    &entry.window_label,
                    DOCK_STATE_EVENT,
                    DockStatePayload {
                        window_label: entry.window_label.clone(),
                        note_id: active_note_id,
                        dock_edge: Some(edge),
                        visual_state: DockVisualState::Hidden,
                        auto_hide_paused,
                        dock_hide_mode: DockHideMode::Tag,
                        handle_offset: Some(geom.handle_offset),
                        handle_length: Some(geom.handle_length),
                        handle_thickness: Some(geom.handle_thickness),
                    },
                );

                #[cfg(not(target_os = "windows"))]
                {
                    let (hx, hy) = compute_hidden_position_with_peek(
                        entry.exp_rect,
                        work_rect,
                        edge,
                        entry.scale,
                        peek_logical,
                    );
                    if entry.win_rect.x != hx || entry.win_rect.y != hy {
                        let _ = entry.win.set_position(PhysicalPosition::new(hx, hy));
                    }

                    // Read geometry outside the mutex to prevent lock-order deadlocks.
                    if let Some(updated_rect) = read_window_rect(&entry.win) {
                        if let Ok(mut guard) = self.inner.lock() {
                            if let Some(rt) = guard.windows.get_mut(&entry.window_label) {
                                if rt.visual_state == DockVisualState::Hidden {
                                    rt.last_known_rect = Some(updated_rect);
                                }
                            }
                        }
                    }
                }
            }
        }
    }

}
