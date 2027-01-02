use std::collections::HashMap;
use std::thread;
use std::time::{Duration, Instant};

use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, WebviewWindow};

use crate::platform;
use crate::settings::DockHideMode;
use crate::windows::{MergePreviewPayload, MERGE_PREVIEW_EVENT};

use super::geometry::{
    compute_expanded_position, compute_hidden_position_with_peek, compute_strip_hidden_position,
    detect_snap_edge, find_merge_target_window, is_cursor_in_keep_open_zone,
    is_cursor_in_strip_trigger_zone, is_hidden_position_drifted, is_minimized_or_degenerate_rect,
    is_user_drag_move, should_auto_detach_dock, MergeCandidateRect,
};
use super::handle::{is_cursor_in_tag_trigger_zone, preferred_handle_slot_for_rect};
use super::io::{
    persist_geometry_and_dock, persist_normal_geometry, read_all_monitor_full_rects,
    read_monitor_full_rect, read_window_and_work_area, read_window_rect,
};
use super::state::{DockManager, HiddenHealState, NoteWindowRuntime};
use super::types::{
    should_attempt_topmost_heal, should_expand_strip_on_click, should_keep_expanded_dock_open,
    DockStatePayload, DockVisualState, RectPx,
};
use super::{
    ACTIVE_POLL_MS, DOCK_STATE_EVENT, HIDDEN_POLL_MS, HIDE_LEAVE_DELAY_MS,
    HOVER_EXPAND_DEBOUNCE_MS, IDLE_POLL_MS, MOVE_DEBOUNCE_MS, POST_ANIM_IGNORE_MS,
    RESIZE_SUPPRESS_MERGE_MS, SELF_HEAL_STYLE_INTERVAL_MS, STRIP_HOVER_EXPAND_DEBOUNCE_MS,
    TOPMOST_HEAL_INTERVAL_MS, TYPING_GRACE_MS,
};

impl DockManager {
    /// Starts the single background coordinator thread handling debounced geometry saves,
    /// drag-to-merge titlebar overlap previews, edge auto-dock/auto-detach, and cursor-proximity
    /// hover expand/auto-hide.
    pub fn start_coordinator(&self, app: AppHandle) {
        let manager = self.clone();
        let mut hidden_heal_states: HashMap<String, HiddenHealState> = HashMap::new();
        let mut last_topmost_heal_at: HashMap<String, Instant> = HashMap::new();
        let mut strip_cached_geom: HashMap<String, (RectPx, RectPx, f64)> = HashMap::new();
        thread::spawn(move || loop {
            let (has_active_work, hide_mode, strip_width, peek_strip, handle_length, snapshot) =
                match manager.inner.lock() {
                    Ok(guard) => {
                        let active = guard.windows.values().any(|rt| {
                            rt.revealed
                                && (rt.dock_edge.is_some()
                                    || rt.last_user_move_at.is_some()
                                    || rt.active_merge_target.is_some()
                                    || rt.latest_moved_pos.is_some())
                        });
                        let snap: Vec<(String, NoteWindowRuntime)> = guard
                            .windows
                            .iter()
                            .map(|(k, v)| (k.clone(), v.clone()))
                            .collect();
                        (
                            active,
                            guard.hide_mode,
                            guard.strip_width_logical,
                            guard.peek_strip_logical,
                            guard.handle_length_logical,
                            snap,
                        )
                    }
                    Err(_) => break,
                };

            if !has_active_work {
                hidden_heal_states.clear();
                last_topmost_heal_at.clear();
                strip_cached_geom.clear();
                thread::sleep(Duration::from_millis(IDLE_POLL_MS));
                continue;
            }

            let mouse_down = platform::is_primary_mouse_down();
            let now = Instant::now();
            let mut is_dragging_note_window = false;

            // 0. Mid-drag titlebar overlap detection & merge-on-drop (strictly using cached
            //    `latest_moved_pos` / `last_known_rect` so we never deadlock on Win32 main thread).
            if mouse_down {
                let active_drag = snapshot
                    .iter()
                    .filter(|(_, rt)| {
                        if !rt.revealed
                            || rt.animating
                            || rt.visual_state == DockVisualState::Hidden
                        {
                            return false;
                        }
                        let (Some(moved), Some(base)) = (rt.latest_moved_pos, rt.last_known_rect)
                        else {
                            return false;
                        };
                        let actually_moved =
                            (moved.x - base.x).abs() > 2 || (moved.y - base.y).abs() > 2;
                        let recently_resized = rt.last_resize_event_at.is_some_and(|t| {
                            now.saturating_duration_since(t) <= Duration::from_millis(RESIZE_SUPPRESS_MERGE_MS)
                        });
                        actually_moved && !recently_resized
                    })
                    .max_by_key(|(_, rt)| rt.last_move_event_at);

                if let Some((dragged_label, dragged_rt)) = active_drag {
                    is_dragging_note_window = true;
                    let moved = dragged_rt.latest_moved_pos.unwrap();
                    let base = dragged_rt.last_known_rect.unwrap();
                    let dragged_rect = RectPx {
                        x: moved.x,
                        y: moved.y,
                        width: base.width,
                        height: base.height,
                    };
                    let candidates: Vec<MergeCandidateRect> = snapshot
                        .iter()
                        .filter_map(|(other_label, other_rt)| {
                            if other_label == dragged_label
                                || !other_rt.revealed
                                || other_rt.animating
                                || other_rt.visual_state == DockVisualState::Hidden
                            {
                                return None;
                            }
                            if app.get_webview_window(other_label).is_none() {
                                return None;
                            }
                            let rect = other_rt.last_known_rect?;
                            Some(MergeCandidateRect {
                                window_label: other_label.clone(),
                                rect,
                                scale: other_rt.last_scale_factor,
                            })
                        })
                        .collect();

                    let next_target = find_merge_target_window(
                        dragged_label,
                        dragged_rect,
                        dragged_rt.last_scale_factor,
                        &candidates,
                    );

                    if next_target != dragged_rt.active_merge_target {
                        let prev_target = if let Ok(mut guard) = manager.inner.lock() {
                            if let Some(entry) = guard.windows.get_mut(dragged_label) {
                                let prev = entry.active_merge_target.take();
                                entry.active_merge_target = next_target.clone();
                                prev
                            } else {
                                None
                            }
                        } else {
                            None
                        };

                        if let Some(prev) = prev_target {
                            let _ = app.emit_to(
                                &prev,
                                MERGE_PREVIEW_EVENT,
                                MergePreviewPayload {
                                    active: false,
                                    incoming_count: 0,
                                },
                            );
                        }
                        if let Some(next) = next_target {
                            let _ = app.emit_to(
                                &next,
                                MERGE_PREVIEW_EVENT,
                                MergePreviewPayload {
                                    active: true,
                                    incoming_count: dragged_rt.tab_count.max(1),
                                },
                            );
                        }
                    }
                }
            } else {
                // Mouse released: if any dragged window had an active merge target, merge
                // immediately BEFORE debounced auto-dock (`detect_snap_edge`) can trigger!
                let mut merged_any = false;
                for (dragged_label, rt) in &snapshot {
                    if rt.active_merge_target.is_none() {
                        continue;
                    }
                    let claimed_target = if let Ok(mut guard) = manager.inner.lock() {
                        if let Some(entry) = guard.windows.get_mut(dragged_label) {
                            let target = entry.active_merge_target.take();
                            entry.latest_moved_pos = None;
                            entry.last_user_move_at = None;
                            entry.user_drag_detected = false;
                            target
                        } else {
                            None
                        }
                    } else {
                        None
                    };

                    if let Some(target_label) = claimed_target {
                        let _ = app.emit_to(
                            &target_label,
                            MERGE_PREVIEW_EVENT,
                            MergePreviewPayload {
                                active: false,
                                incoming_count: 0,
                            },
                        );
                        let _ = crate::windows::merge_windows_into_target(
                            &app,
                            &target_label,
                            dragged_label,
                        );
                        merged_any = true;
                    }
                }
                if merged_any {
                    thread::sleep(Duration::from_millis(ACTIVE_POLL_MS));
                    continue;
                }
            }

            let cursor = app.cursor_position().ok();
            let all_docked_hidden = !snapshot.is_empty()
                && snapshot.iter().all(|(_, rt)| {
                    rt.dock_edge.is_some()
                        && rt.visual_state == DockVisualState::Hidden
                        && !rt.animating
                        && rt.last_user_move_at.is_none()
                });

            for (window_label, rt) in snapshot {
                if rt.animating || !rt.revealed {
                    continue;
                }
                let Some(win) = app.get_webview_window(&window_label) else {
                    hidden_heal_states.remove(&window_label);
                    last_topmost_heal_at.remove(&window_label);
                    strip_cached_geom.remove(&window_label);
                    continue;
                };
                if !mouse_down
                    && rt.visual_state != DockVisualState::Hidden
                    && win.is_minimized().unwrap_or(false)
                {
                    continue;
                }
                if rt.visual_state != DockVisualState::Hidden {
                    hidden_heal_states.remove(&window_label);
                    last_topmost_heal_at.remove(&window_label);
                    strip_cached_geom.remove(&window_label);
                }

                // 1. Handle debounced post-move / post-resize geometry save & auto-snap/detach
                if !mouse_down && rt.visual_state != DockVisualState::Hidden {
                    if let Some(moved_at) = rt.last_user_move_at {
                        if now.saturating_duration_since(moved_at) >= Duration::from_millis(MOVE_DEBOUNCE_MS) {
                            let claimed = manager
                                .inner
                                .lock()
                                .ok()
                                .and_then(|mut guard| {
                                    if let Some(entry) = guard.windows.get_mut(&window_label) {
                                        if entry.last_user_move_at == Some(moved_at)
                                            && entry.revealed
                                            && !entry.animating
                                            && entry.visual_state != DockVisualState::Hidden
                                        {
                                            let was_user_drag = entry.user_drag_detected;
                                            entry.last_user_move_at = None;
                                            entry.user_drag_detected = false;
                                            entry.latest_moved_pos = None;
                                            return Some(was_user_drag);
                                        }
                                    }
                                    None
                                });
                            if let Some(user_drag_detected) = claimed {
                                manager.handle_settled_geometry(
                                    &app,
                                    &win,
                                    &window_label,
                                    &rt,
                                    user_drag_detected,
                                );
                                continue;
                            }
                        }
                    }
                }

                // 2. Handle hover/click expand & leave auto-hide for docked windows
                let Some(edge) = rt.dock_edge else {
                    continue;
                };

                #[cfg(target_os = "windows")]
                if rt.visual_state == DockVisualState::Hidden && hide_mode == DockHideMode::Tag {
                    // On Windows in `Tag` mode, the Tauri sticky window is hidden via `hide_window`
                    // while its pure-Win32 layered edge handle is visible. Never skip polling
                    // because the Tauri window is hidden, and skip off-screen position drift healing.
                    hidden_heal_states.remove(&window_label);
                    let elapsed_ms = last_topmost_heal_at
                        .get(&window_label)
                        .map(|t| now.duration_since(*t).as_millis() as u64);
                    if elapsed_ms.map_or(true, |ms| ms >= TOPMOST_HEAL_INTERVAL_MS)
                        && should_attempt_topmost_heal(
                            true,
                            platform::is_fullscreen_app_active(),
                            elapsed_ms,
                        )
                    {
                        last_topmost_heal_at.insert(window_label.clone(), now);
                        platform::ensure_dock_handle_topmost(&app, &window_label);
                    }
                    let cached = match (rt.expanded_rect, rt.hidden_work_area) {
                        (Some(exp), Some((work, sc))) => Some((exp, work, sc)),
                        _ if !mouse_down => {
                            read_window_and_work_area(&win).map(|(w_rect, work, sc)| {
                                let exp = rt.expanded_rect.unwrap_or(w_rect);
                                (exp, work, sc)
                            })
                        }
                        _ => None,
                    };
                    let Some((exp_rect, work_rect, scale)) = cached else {
                        continue;
                    };
                    let (slot_start, slot_len) = rt.handle_slot.unwrap_or_else(|| {
                        preferred_handle_slot_for_rect(exp_rect, edge, scale, handle_length)
                    });
                    let Some(cursor_pos) = cursor else {
                        continue;
                    };
                    let in_trigger = !is_dragging_note_window
                        && is_cursor_in_tag_trigger_zone(
                            cursor_pos.x,
                            cursor_pos.y,
                            slot_start,
                            slot_len,
                            work_rect,
                            edge,
                            scale,
                            peek_strip,
                        );
                    if in_trigger {
                        if mouse_down {
                            manager.expand_docked_window(
                                &app,
                                &window_label,
                                edge,
                                crate::telemetry::DockExpandTrigger::Hover,
                            );
                        } else {
                            let entered_at = match rt.hover_entered_at {
                                Some(t) => t,
                                None => {
                                    if let Ok(mut guard) = manager.inner.lock() {
                                        if let Some(entry) = guard.windows.get_mut(&window_label) {
                                            entry.hover_entered_at = Some(now);
                                        }
                                    }
                                    now
                                }
                            };
                            if now.duration_since(entered_at)
                                >= Duration::from_millis(HOVER_EXPAND_DEBOUNCE_MS)
                            {
                                manager.expand_docked_window(
                                    &app,
                                    &window_label,
                                    edge,
                                    crate::telemetry::DockExpandTrigger::Hover,
                                );
                            }
                        }
                    } else if rt.hover_entered_at.is_some() {
                        if let Ok(mut guard) = manager.inner.lock() {
                            if let Some(entry) = guard.windows.get_mut(&window_label) {
                                entry.hover_entered_at = None;
                            }
                        }
                    }
                    continue;
                }

                // Skip blocking OS geometry queries while dragging, but allow direct clicks on
                // a hidden Strip-mode edge to expand immediately using cached geometry.
                if mouse_down {
                    if let (Some(cursor_pos), Some((cached_win, cached_work, cached_scale))) =
                        (cursor, strip_cached_geom.get(&window_label).copied())
                    {
                        let in_trigger = is_cursor_in_strip_trigger_zone(
                            cursor_pos.x,
                            cursor_pos.y,
                            cached_win,
                            cached_work,
                            edge,
                            cached_scale,
                            strip_width,
                        );
                        if should_expand_strip_on_click(
                            rt.visual_state,
                            hide_mode,
                            mouse_down,
                            is_dragging_note_window,
                            in_trigger,
                        ) {
                            manager.expand_docked_window(
                                &app,
                                &window_label,
                                edge,
                                crate::telemetry::DockExpandTrigger::Hover,
                            );
                        }
                    }
                    continue;
                }
                let Some((win_rect, work_rect, scale)) = read_window_and_work_area(&win) else {
                    continue;
                };
                manager.set_scale_factor(&window_label, scale);

                if rt.visual_state == DockVisualState::Hidden {
                    if hide_mode == DockHideMode::Strip {
                        strip_cached_geom.insert(window_label.clone(), (win_rect, work_rect, scale));
                    }
                    let exp_rect = rt
                        .expanded_rect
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
                        .unwrap_or(win_rect);

                    // Self-heal if OS shifted a docked-hidden window away from its expected edge
                    // position (e.g. after display topology changes or account switches).
                    let (expected_hx, expected_hy) = match hide_mode {
                        DockHideMode::Strip => compute_strip_hidden_position(
                            exp_rect,
                            work_rect,
                            edge,
                            scale,
                            strip_width,
                        ),
                        DockHideMode::Tag => compute_hidden_position_with_peek(
                            exp_rect,
                            work_rect,
                            edge,
                            scale,
                            peek_strip,
                        ),
                    };

                    if is_hidden_position_drifted(win_rect, expected_hx, expected_hy, scale) {
                        let previous_heal = hidden_heal_states.get(&window_label).copied();
                        let can_attempt = previous_heal
                            .map_or(true, |state| now >= state.next_attempt_at);
                        if can_attempt {
                            let still_hidden = if let Ok(mut guard) = manager.inner.lock() {
                                if guard.hide_mode != hide_mode {
                                    false
                                } else if let Some(entry) = guard.windows.get_mut(&window_label) {
                                    if entry.revealed
                                        && !entry.animating
                                        && entry.visual_state == DockVisualState::Hidden
                                        && entry.dock_edge == Some(edge)
                                    {
                                        entry.ignore_moved_until =
                                            Some(now + Duration::from_millis(POST_ANIM_IGNORE_MS));
                                        true
                                    } else {
                                        false
                                    }
                                } else {
                                    false
                                }
                            } else {
                                false
                            };
                            if !still_hidden {
                                hidden_heal_states.remove(&window_label);
                                continue;
                            }
                            let _ =
                                win.set_position(PhysicalPosition::new(expected_hx, expected_hy));

                            let should_restore_style = previous_heal
                                .and_then(|state| state.last_style_at)
                                .map_or(true, |last| {
                                    now.duration_since(last)
                                        >= Duration::from_millis(SELF_HEAL_STYLE_INTERVAL_MS)
                                });
                            if should_restore_style {
                                platform::apply_sticky_window_style(&win);
                                if !platform::is_fullscreen_app_active() {
                                    let _ = platform::ensure_window_topmost_no_activate(&win);
                                }
                            }

                            let attempts = previous_heal
                                .map_or(1, |state| state.attempts.saturating_add(1));
                            hidden_heal_states.insert(
                                window_label.clone(),
                                HiddenHealState {
                                    attempts,
                                    next_attempt_at: now
                                        + HiddenHealState::delay_for_attempt(attempts),
                                    last_style_at: if should_restore_style {
                                        Some(now)
                                    } else {
                                        previous_heal.and_then(|state| state.last_style_at)
                                    },
                                },
                            );

                            // Read geometry outside the mutex: window getters block on the main
                            // event loop, whose move/resize callbacks lock `inner`.
                            if let Some(updated_rect) = read_window_rect(&win) {
                                if let Ok(mut guard) = manager.inner.lock() {
                                    if let Some(entry) = guard.windows.get_mut(&window_label) {
                                        entry.last_known_rect = Some(updated_rect);
                                    }
                                }
                            }
                            continue;
                        }
                    } else {
                        hidden_heal_states.remove(&window_label);
                        if hide_mode == DockHideMode::Strip {
                            let elapsed_ms = last_topmost_heal_at
                                .get(&window_label)
                                .map(|t| now.duration_since(*t).as_millis() as u64);
                            if elapsed_ms.map_or(true, |ms| ms >= TOPMOST_HEAL_INTERVAL_MS)
                                && should_attempt_topmost_heal(
                                    true,
                                    platform::is_fullscreen_app_active(),
                                    elapsed_ms,
                                )
                            {
                                let still_hidden_strip = manager
                                    .inner
                                    .lock()
                                    .ok()
                                    .and_then(|g| {
                                        if g.hide_mode != DockHideMode::Strip {
                                            return Some(false);
                                        }
                                        g.windows.get(&window_label).map(|entry| {
                                            entry.visual_state == DockVisualState::Hidden
                                                && !entry.animating
                                        })
                                    })
                                    .unwrap_or(false);
                                if still_hidden_strip {
                                    last_topmost_heal_at.insert(window_label.clone(), now);
                                    platform::set_window_no_activate(&win, true);
                                    let _ = platform::ensure_window_topmost_no_activate(&win);
                                }
                            }
                        }
                    }

                    let Some(cursor_pos) = cursor else {
                        continue;
                    };

                    let (in_trigger, debounce_ms) = match hide_mode {
                        DockHideMode::Strip => (
                            !is_dragging_note_window
                                && is_cursor_in_strip_trigger_zone(
                                    cursor_pos.x,
                                    cursor_pos.y,
                                    win_rect,
                                    work_rect,
                                    edge,
                                    scale,
                                    strip_width,
                                ),
                            STRIP_HOVER_EXPAND_DEBOUNCE_MS,
                        ),
                        DockHideMode::Tag => {
                            let (slot_start, slot_len) = rt.handle_slot.unwrap_or_else(|| {
                                preferred_handle_slot_for_rect(exp_rect, edge, scale, handle_length)
                            });
                            (
                                !is_dragging_note_window
                                    && is_cursor_in_tag_trigger_zone(
                                        cursor_pos.x,
                                        cursor_pos.y,
                                        slot_start,
                                        slot_len,
                                        work_rect,
                                        edge,
                                        scale,
                                        peek_strip,
                                    ),
                                HOVER_EXPAND_DEBOUNCE_MS,
                            )
                        }
                    };

                    if in_trigger {
                        let entered_at = match rt.hover_entered_at {
                            Some(t) => t,
                            None => {
                                if let Ok(mut guard) = manager.inner.lock() {
                                    if let Some(entry) = guard.windows.get_mut(&window_label) {
                                        entry.hover_entered_at = Some(now);
                                    }
                                }
                                now
                            }
                        };
                        if now.duration_since(entered_at) >= Duration::from_millis(debounce_ms) {
                            manager.expand_docked_window(
                                &app,
                                &window_label,
                                edge,
                                crate::telemetry::DockExpandTrigger::Hover,
                            );
                        }
                    } else if rt.hover_entered_at.is_some() {
                        if let Ok(mut guard) = manager.inner.lock() {
                            if let Some(entry) = guard.windows.get_mut(&window_label) {
                                entry.hover_entered_at = None;
                            }
                        }
                    }
                    continue;
                }

                let Some(cursor_pos) = cursor else {
                    continue;
                };

                match rt.visual_state {
                    DockVisualState::Hidden => {}
                    DockVisualState::Expanded => {
                        let typing_recently = rt.last_typing_at.is_some_and(|t| {
                            now.duration_since(t) < Duration::from_millis(TYPING_GRACE_MS)
                        });
                        let keep_open = should_keep_expanded_dock_open(
                            rt.auto_hide_paused,
                            mouse_down,
                            rt.hold_open,
                            rt.selection_hold,
                            typing_recently,
                            is_cursor_in_keep_open_zone(
                                cursor_pos.x,
                                cursor_pos.y,
                                win_rect,
                                scale,
                            ),
                        );

                        if keep_open {
                            if rt.mouse_left_at.is_some() {
                                if let Ok(mut guard) = manager.inner.lock() {
                                    if let Some(entry) = guard.windows.get_mut(&window_label) {
                                        entry.mouse_left_at = None;
                                    }
                                }
                            }
                        } else {
                            let left_at = match rt.mouse_left_at {
                                Some(t) => t,
                                None => {
                                    if let Ok(mut guard) = manager.inner.lock() {
                                        if let Some(entry) = guard.windows.get_mut(&window_label) {
                                            entry.mouse_left_at = Some(now);
                                        }
                                    }
                                    now
                                }
                            };
                            if now.duration_since(left_at)
                                >= Duration::from_millis(HIDE_LEAVE_DELAY_MS)
                            {
                                manager.hide_docked_window(&app, &window_label, edge);
                            }
                        }
                    }
                    DockVisualState::Normal => {}
                }
            }

            let poll_ms = if all_docked_hidden && !mouse_down {
                HIDDEN_POLL_MS
            } else {
                ACTIVE_POLL_MS
            };
            thread::sleep(Duration::from_millis(poll_ms));
        });
    }

    fn handle_settled_geometry(
        &self,
        app: &AppHandle,
        win: &WebviewWindow,
        window_label: &str,
        rt: &NoteWindowRuntime,
        user_drag_detected: bool,
    ) {
        let Some((win_rect, work_rect, scale)) = read_window_and_work_area(win) else {
            return;
        };
        if win.is_minimized().unwrap_or(false)
            || is_minimized_or_degenerate_rect(win_rect)
            || work_rect.width <= 0
            || work_rect.height <= 0
        {
            return;
        }
        self.set_scale_factor(window_label, scale);
        let all_full_monitors = read_all_monitor_full_rects(app);
        let current_full = read_monitor_full_rect(&win).unwrap_or(work_rect);

        if let Some(edge) = rt.dock_edge {
            if should_auto_detach_dock(user_drag_detected, win_rect, work_rect, edge, scale) {
                // User dragged the docked window away from the screen edge -> auto-undock.
                platform::remove_dock_handle(app, window_label);
                platform::set_window_no_activate(win, false);
                let (latest_pinned, active_note_id) = if let Ok(mut guard) = self.inner.lock() {
                    if let Some(entry) = guard.windows.get_mut(window_label) {
                        entry.dock_edge = None;
                        entry.visual_state = DockVisualState::Normal;
                        entry.auto_hide_paused = false;
                        entry.expanded_rect = None;
                        entry.hidden_work_area = None;
                        entry.handle_slot = None;
                        entry.handle_metrics = None;
                        entry.applied_handle_visual = None;
                        entry.mouse_left_at = None;
                        entry.hover_entered_at = None;
                        entry.last_known_rect = Some(win_rect);
                        entry.latest_moved_pos = None;
                        (entry.pinned, entry.active_note_id.clone())
                    } else {
                        (rt.pinned, rt.active_note_id.clone())
                    }
                } else {
                    (rt.pinned, rt.active_note_id.clone())
                };
                self.sync_effective_topmost(window_label, win, latest_pinned);
                persist_geometry_and_dock(
                    app,
                    window_label,
                    win_rect.x,
                    win_rect.y,
                    win_rect,
                    scale,
                    None,
                );
                let _ = app.emit_to(
                    window_label,
                    DOCK_STATE_EVENT,
                    DockStatePayload {
                        window_label: window_label.to_string(),
                        note_id: active_note_id,
                        dock_edge: None,
                        visual_state: DockVisualState::Normal,
                        auto_hide_paused: false,
                        dock_hide_mode: self.hide_mode(),
                        handle_offset: None,
                        handle_length: None,
                        handle_thickness: None,
                    },
                );
                self.recompute_stagger_slots(app, Some(edge));
                crate::telemetry::record_event(
                    app,
                    crate::telemetry::TelemetryEvent::DockToggled(
                        crate::telemetry::DockToggledProps {
                            action: crate::telemetry::DockToggleAction::Undocked,
                            edge: crate::telemetry::DockToggleEdge::from(edge),
                            hide_mode: crate::telemetry::TelemetryDockHideMode::from(
                                self.hide_mode(),
                            ),
                        },
                    ),
                );
            } else {
                // Still docked: align flush to edge and persist expanded geometry.
                let (ex, ey) = compute_expanded_position(win_rect, work_rect, edge);
                let exp_rect = RectPx {
                    x: ex,
                    y: ey,
                    width: win_rect.width,
                    height: win_rect.height,
                };
                if (ex - win_rect.x).abs() > 1 || (ey - win_rect.y).abs() > 1 {
                    if let Ok(mut guard) = self.inner.lock() {
                        if let Some(entry) = guard.windows.get_mut(window_label) {
                            entry.expanded_rect = Some(exp_rect);
                        }
                    }
                    self.animate_to(
                        app,
                        window_label,
                        ex,
                        ey,
                        Some(edge),
                        DockVisualState::Expanded,
                    );
                } else if let Ok(mut guard) = self.inner.lock() {
                    if let Some(entry) = guard.windows.get_mut(window_label) {
                        entry.last_known_rect = Some(win_rect);
                        entry.latest_moved_pos = None;
                        entry.expanded_rect = Some(exp_rect);
                    }
                }
                persist_geometry_and_dock(
                    app,
                    window_label,
                    ex,
                    ey,
                    win_rect,
                    scale,
                    Some(edge),
                );
                self.recompute_stagger_slots(app, Some(edge));
            }
        } else if let Some(edge) = (user_drag_detected
            && is_user_drag_move(rt.last_known_rect, win_rect))
            .then(|| detect_snap_edge(win_rect, work_rect, current_full, &all_full_monitors, scale))
            .flatten()
        {
            // User dragged a normal window to an outer screen edge -> auto-dock.
            let (ex, ey) = compute_expanded_position(win_rect, work_rect, edge);
            let exp_rect = RectPx {
                x: ex,
                y: ey,
                width: win_rect.width,
                height: win_rect.height,
            };
            if let Ok(mut guard) = self.inner.lock() {
                if let Some(entry) = guard.windows.get_mut(window_label) {
                    entry.expanded_rect = Some(exp_rect);
                }
            }
            self.sync_effective_topmost(window_label, win, true);
            persist_geometry_and_dock(app, window_label, ex, ey, win_rect, scale, Some(edge));
            self.animate_to(
                app,
                window_label,
                ex,
                ey,
                Some(edge),
                DockVisualState::Expanded,
            );
            self.recompute_stagger_slots(app, Some(edge));
            crate::telemetry::record_event(
                app,
                crate::telemetry::TelemetryEvent::DockToggled(
                    crate::telemetry::DockToggledProps {
                        action: crate::telemetry::DockToggleAction::Docked,
                        edge: crate::telemetry::DockToggleEdge::from(edge),
                        hide_mode: crate::telemetry::TelemetryDockHideMode::from(self.hide_mode()),
                    },
                ),
            );
        } else {
            // Normal window move/resize -> persist logical geometry and update baseline rect.
            if let Ok(mut guard) = self.inner.lock() {
                if let Some(entry) = guard.windows.get_mut(window_label) {
                    entry.last_known_rect = Some(win_rect);
                    entry.latest_moved_pos = None;
                }
            }
            persist_normal_geometry(app, window_label, win_rect, scale, rt.collapsed);
        }
    }
}
