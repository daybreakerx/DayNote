use std::thread;
use std::time::{Duration, Instant};

use daynote_core::DockEdge;
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition};

use crate::platform;
use crate::settings::DockHideMode;

use super::geometry::ease_out_cubic;
use super::io::read_window_rect;
use super::state::DockManager;
use super::types::{DockStatePayload, DockVisualState};
use super::{ANIM_STEPS, ANIM_STEP_MS, DOCK_STATE_EVENT, POST_ANIM_IGNORE_MS};

impl DockManager {
    /// Smoothly animates the window to `(target_x, target_y)`, preempting any earlier in-flight
    /// animation via `anim_gen`. Never toggles Win32 `GWL_STYLE` (`set_resizable`) or broadcasts
    /// globally to sibling windows.
    pub(super) fn animate_to(
        &self,
        app: &AppHandle,
        window_label: &str,
        target_x: i32,
        target_y: i32,
        dock_edge: Option<DockEdge>,
        target_state: DockVisualState,
    ) {
        self.animate_to_with_start(
            app,
            window_label,
            None,
            target_x,
            target_y,
            dock_edge,
            target_state,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn animate_to_with_start(
        &self,
        app: &AppHandle,
        window_label: &str,
        start_pos_override: Option<(i32, i32)>,
        target_x: i32,
        target_y: i32,
        dock_edge: Option<DockEdge>,
        target_state: DockVisualState,
    ) {
        let Some(win) = app.get_webview_window(window_label) else {
            return;
        };
        if target_state != DockVisualState::Hidden {
            platform::remove_dock_handle(app, window_label);
        }
        let (start_x, start_y) = match start_pos_override {
            Some(pos) => pos,
            None => match win.outer_position() {
                Ok(pos) => (pos.x, pos.y),
                Err(_) => return,
            },
        };

        let (my_gen, auto_hide_paused, hide_mode, metrics, active_note_id) = {
            let Ok(mut guard) = self.inner.lock() else {
                return;
            };
            let hide_mode = guard.hide_mode;
            let Some(rt) = guard.windows.get_mut(window_label) else {
                return;
            };
            rt.anim_gen = rt.anim_gen.wrapping_add(1);
            rt.animating = true;
            rt.visual_state = target_state;
            rt.dock_edge = dock_edge;
            if dock_edge.is_none() {
                rt.auto_hide_paused = false;
                rt.expanded_rect = None;
                rt.hidden_work_area = None;
                rt.handle_slot = None;
            }
            if target_state != DockVisualState::Hidden {
                rt.handle_metrics = None;
                rt.applied_handle_visual = None;
                rt.hidden_work_area = None;
            }
            rt.last_user_move_at = None;
            rt.user_drag_detected = false;
            rt.latest_moved_pos = None;
            rt.mouse_left_at = None;
            rt.hover_entered_at = None;
            let metrics =
                if hide_mode == DockHideMode::Tag && target_state == DockVisualState::Hidden {
                    rt.handle_metrics
                } else {
                    None
                };
            (
                rt.anim_gen,
                rt.auto_hide_paused,
                hide_mode,
                metrics,
                rt.active_note_id.clone(),
            )
        };

        let (handle_offset, handle_length, handle_thickness) = match metrics {
            Some((off, len, thick)) => (Some(off), Some(len), Some(thick)),
            None => (None, None, None),
        };
        let _ = app.emit_to(
            window_label,
            DOCK_STATE_EVENT,
            DockStatePayload {
                window_label: window_label.to_string(),
                note_id: active_note_id,
                dock_edge,
                visual_state: target_state,
                auto_hide_paused,
                dock_hide_mode: hide_mode,
                handle_offset,
                handle_length,
                handle_thickness,
            },
        );

        let manager = self.clone();
        let app_handle = app.clone();
        let label_owned = window_label.to_string();
        let sx = start_x as f64;
        let sy = start_y as f64;
        let dx = target_x as f64 - sx;
        let dy = target_y as f64 - sy;

        thread::spawn(move || {
            if dx.abs() < 1.0 && dy.abs() < 1.0 {
                let _ = win.set_position(PhysicalPosition::new(target_x, target_y));
            } else {
                for step in 1..=ANIM_STEPS {
                    let still_current = manager
                        .inner
                        .lock()
                        .ok()
                        .and_then(|g| g.windows.get(&label_owned).map(|rt| rt.anim_gen == my_gen))
                        .unwrap_or(false);
                    if !still_current {
                        return;
                    }
                    let t = ease_out_cubic(step as f64 / ANIM_STEPS as f64);
                    let nx = (sx + dx * t).round() as i32;
                    let ny = (sy + dy * t).round() as i32;
                    if win.set_position(PhysicalPosition::new(nx, ny)).is_err() {
                        break;
                    }
                    if step < ANIM_STEPS {
                        thread::sleep(Duration::from_millis(ANIM_STEP_MS));
                    }
                }
            }

            let final_rect = read_window_rect(&win);
            let should_finalize_windows_tag_hide = if let Ok(mut guard) = manager.inner.lock() {
                let is_tag_mode = guard.hide_mode == DockHideMode::Tag;
                if let Some(rt) = guard.windows.get_mut(&label_owned) {
                    if rt.anim_gen == my_gen {
                        rt.animating = false;
                        rt.last_user_move_at = None;
                        rt.user_drag_detected = false;
                        rt.latest_moved_pos = None;
                        if let Some(r) = final_rect {
                            rt.last_known_rect = Some(r);
                            if rt.visual_state == DockVisualState::Expanded {
                                rt.expanded_rect = Some(r);
                            }
                        }
                        rt.ignore_moved_until =
                            Some(Instant::now() + Duration::from_millis(POST_ANIM_IGNORE_MS));
                        if target_state == DockVisualState::Hidden && is_tag_mode {
                            rt.applied_handle_visual = None;
                            true
                        } else {
                            false
                        }
                    } else {
                        false
                    }
                } else {
                    false
                }
            } else {
                false
            };

            #[cfg(target_os = "windows")]
            if should_finalize_windows_tag_hide {
                manager.recompute_stagger_slots(&app_handle, dock_edge);
                let still_hidden_tag = manager
                    .inner
                    .lock()
                    .ok()
                    .and_then(|g| {
                        if g.hide_mode != DockHideMode::Tag {
                            return Some(false);
                        }
                        g.windows.get(&label_owned).map(|rt| {
                            rt.anim_gen == my_gen && rt.visual_state == DockVisualState::Hidden
                        })
                    })
                    .unwrap_or(false);
                if still_hidden_tag {
                    platform::hide_window(&win);
                }
            }
            #[cfg(not(target_os = "windows"))]
            let _ = (should_finalize_windows_tag_hide, &app_handle);

            if target_state == DockVisualState::Hidden {
                let still_hidden_strip = manager
                    .inner
                    .lock()
                    .ok()
                    .and_then(|g| {
                        if g.hide_mode != DockHideMode::Strip {
                            return Some(false);
                        }
                        g.windows.get(&label_owned).map(|rt| {
                            rt.anim_gen == my_gen && rt.visual_state == DockVisualState::Hidden
                        })
                    })
                    .unwrap_or(false);
                if still_hidden_strip {
                    platform::set_window_no_activate(&win, true);
                    if !platform::is_fullscreen_app_active() {
                        let _ = platform::ensure_window_topmost_no_activate(&win);
                    }
                }
            }
        });
    }

}
