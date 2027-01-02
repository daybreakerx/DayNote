use std::time::{Duration, Instant};

use daynote_core::DockEdge;
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition};

use crate::platform;
use crate::settings::DockHideMode;

use super::geometry::{
    compute_expanded_position, compute_hidden_position_with_peek, compute_strip_hidden_position,
    compute_undocked_position, nearest_dock_edge,
};
use super::io::{
    persist_geometry_and_dock, read_all_monitor_full_rects, read_monitor_full_rect,
    read_window_and_work_area,
};
use super::state::DockManager;
use super::types::{
    should_expand_after_pause_toggle, DockStatePayload, DockVisualState, RectPx,
};
use super::{DOCK_STATE_EVENT, POST_ANIM_IGNORE_MS};

impl DockManager {
    /// Toggles the in-memory "pause auto-hide" flag for a docked window without moving any
    /// expanded window. Returns `None` when the window is not docked or unknown.
    pub fn toggle_auto_hide_paused_state(&self, window_label: &str) -> Option<DockStatePayload> {
        let mut guard = self.inner.lock().ok()?;
        let hide_mode = guard.hide_mode;
        let rt = guard.windows.get_mut(window_label)?;
        if rt.dock_edge.is_none() {
            return None;
        }
        rt.auto_hide_paused = !rt.auto_hide_paused;
        let (handle_offset, handle_length, handle_thickness) =
            if hide_mode == DockHideMode::Tag && rt.visual_state == DockVisualState::Hidden {
                match rt.handle_metrics {
                    Some((off, len, thick)) => (Some(off), Some(len), Some(thick)),
                    None => (None, None, None),
                }
            } else {
                (None, None, None)
            };
        Some(DockStatePayload {
            window_label: window_label.to_string(),
            note_id: rt.active_note_id.clone(),
            dock_edge: rt.dock_edge,
            visual_state: rt.visual_state,
            auto_hide_paused: rt.auto_hide_paused,
            dock_hide_mode: hide_mode,
            handle_offset,
            handle_length,
            handle_thickness,
        })
    }

    /// Toggles the temporary "pause auto-hide" lock for a docked window. Expanded windows are
    /// never moved; a paused window currently in `Hidden` state first expands cleanly.
    pub fn toggle_auto_hide_paused(&self, app: &AppHandle, window_label: &str) -> DockStatePayload {
        let Some(payload) = self.toggle_auto_hide_paused_state(window_label) else {
            return self.get_dock_state(window_label);
        };
        if should_expand_after_pause_toggle(&payload) {
            if let Some(edge) = payload.dock_edge {
                self.expand_docked_window(
                    app,
                    window_label,
                    edge,
                    crate::telemetry::DockExpandTrigger::PauseToggle,
                );
                return self.get_dock_state(window_label);
            }
        }
        let _ = app.emit_to(window_label, DOCK_STATE_EVENT, &payload);
        payload
    }

    /// Manually sets or clears the dock edge for a sticky window.
    pub fn set_dock_edge(
        &self,
        app: &AppHandle,
        window_label: &str,
        target_edge: Option<DockEdge>,
    ) -> Result<(), String> {
        let Some(win) = app.get_webview_window(window_label) else {
            return Ok(());
        };
        let (hide_mode, prev_edge, prev_visual_state, pinned, saved_expanded, saved_hidden_work) = self
            .inner
            .lock()
            .ok()
            .map(|g| {
                let hide_mode = g.hide_mode;
                let rt_tuple = g
                    .windows
                    .get(window_label)
                    .map(|rt| {
                        (
                            rt.dock_edge,
                            rt.visual_state,
                            rt.pinned,
                            rt.expanded_rect,
                            rt.hidden_work_area,
                        )
                    })
                    .unwrap_or((None, DockVisualState::Normal, false, None, None));
                (
                    hide_mode,
                    rt_tuple.0,
                    rt_tuple.1,
                    rt_tuple.2,
                    rt_tuple.3,
                    rt_tuple.4,
                )
            })
            .unwrap_or((
                DockHideMode::default(),
                None,
                DockVisualState::Normal,
                false,
                None,
                None,
            ));

        let (win_rect, work_rect, scale) = match read_window_and_work_area(&win) {
            Some(tuple) => tuple,
            None => {
                let (Some(exp), Some((work, sc))) = (saved_expanded, saved_hidden_work) else {
                    return Ok(());
                };
                (exp, work, sc)
            }
        };
        self.set_scale_factor(window_label, scale);

        // Always remove any native dock handle and restore normal activation before changing dock edge or undocking.
        platform::remove_dock_handle(app, window_label);
        platform::set_window_no_activate(&win, false);
        let base_rect = saved_expanded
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

        #[cfg(target_os = "windows")]
        if prev_visual_state == DockVisualState::Hidden && !win.is_visible().unwrap_or(false) {
            let _ = win.set_position(PhysicalPosition::new(base_rect.x, base_rect.y));
            let show_win = win.clone();
            let _ = app.run_on_main_thread(move || {
                let _ = show_win.show();
                platform::apply_sticky_window_style(&show_win);
            });
        }
        #[cfg(not(target_os = "windows"))]
        let _ = prev_visual_state;

        match target_edge {
            Some(edge) => {
                let (exp_x, exp_y) = compute_expanded_position(base_rect, work_rect, edge);
                let exp_rect = RectPx {
                    x: exp_x,
                    y: exp_y,
                    width: base_rect.width,
                    height: base_rect.height,
                };
                if let Ok(mut guard) = self.inner.lock() {
                    if let Some(rt) = guard.windows.get_mut(window_label) {
                        rt.expanded_rect = Some(exp_rect);
                        rt.hidden_work_area = None;
                        rt.handle_metrics = None;
                        rt.applied_handle_visual = None;
                        rt.hover_entered_at = None;
                    rt.selection_hold = false;
                    }
                }
                self.sync_effective_topmost(window_label, &win, true);

                persist_geometry_and_dock(
                    app,
                    window_label,
                    exp_x,
                    exp_y,
                    base_rect,
                    scale,
                    Some(edge),
                );
                self.animate_to(
                    app,
                    window_label,
                    exp_x,
                    exp_y,
                    Some(edge),
                    DockVisualState::Expanded,
                );
                self.recompute_stagger_slots(app, Some(edge));
                if let Some(old_edge) = prev_edge {
                    if old_edge != edge {
                        self.recompute_stagger_slots(app, Some(old_edge));
                    }
                }
            }
            None => {
                let (target_x, target_y) = if let Some(edge) = prev_edge {
                    compute_undocked_position(base_rect, work_rect, edge, scale)
                } else {
                    (base_rect.x, base_rect.y)
                };

                self.sync_effective_topmost(window_label, &win, pinned);
                if let Ok(mut guard) = self.inner.lock() {
                    if let Some(rt) = guard.windows.get_mut(window_label) {
                        rt.auto_hide_paused = false;
                        rt.expanded_rect = None;
                        rt.hidden_work_area = None;
                        rt.handle_slot = None;
                        rt.handle_metrics = None;
                        rt.applied_handle_visual = None;
                        rt.hover_entered_at = None;
                    rt.selection_hold = false;
                    }
                }

                persist_geometry_and_dock(
                    app,
                    window_label,
                    target_x,
                    target_y,
                    base_rect,
                    scale,
                    None,
                );
                self.animate_to(
                    app,
                    window_label,
                    target_x,
                    target_y,
                    None,
                    DockVisualState::Normal,
                );
                if let Some(old_edge) = prev_edge {
                    self.recompute_stagger_slots(app, Some(old_edge));
                }
            }
        }

        if target_edge != prev_edge {
            match (target_edge, prev_edge) {
                (Some(edge), _) => {
                    crate::telemetry::record_event(
                        app,
                        crate::telemetry::TelemetryEvent::DockToggled(
                            crate::telemetry::DockToggledProps {
                                action: crate::telemetry::DockToggleAction::Docked,
                                edge: crate::telemetry::DockToggleEdge::from(edge),
                                hide_mode: crate::telemetry::TelemetryDockHideMode::from(hide_mode),
                            },
                        ),
                    );
                }
                (None, Some(old_edge)) => {
                    crate::telemetry::record_event(
                        app,
                        crate::telemetry::TelemetryEvent::DockToggled(
                            crate::telemetry::DockToggledProps {
                                action: crate::telemetry::DockToggleAction::Undocked,
                                edge: crate::telemetry::DockToggleEdge::from(old_edge),
                                hide_mode: crate::telemetry::TelemetryDockHideMode::from(hide_mode),
                            },
                        ),
                    );
                }
                (None, None) => {}
            }
        }
        Ok(())
    }

    /// Toggles docking: if already docked, undocks; otherwise snaps to the nearest outer Left/Right/Top edge.
    pub fn toggle_dock(&self, app: &AppHandle, window_label: &str) -> Result<Option<DockEdge>, String> {
        let current_edge = self
            .inner
            .lock()
            .ok()
            .and_then(|g| g.windows.get(window_label).and_then(|rt| rt.dock_edge));

        if current_edge.is_some() {
            self.set_dock_edge(app, window_label, None)?;
            return Ok(None);
        }

        let all_full_monitors = read_all_monitor_full_rects(app);
        let edge = if let Some(win) = app.get_webview_window(window_label) {
            if let Some((win_rect, work_rect, _)) = read_window_and_work_area(&win) {
                let current_full = read_monitor_full_rect(&win).unwrap_or(work_rect);
                nearest_dock_edge(win_rect, work_rect, current_full, &all_full_monitors)
            } else {
                DockEdge::Right
            }
        } else {
            DockEdge::Right
        };

        self.set_dock_edge(app, window_label, Some(edge))?;
        Ok(Some(edge))
    }

    /// Immediately hides a docked window (e.g. triggered by Esc key).
    pub fn hide_docked_now(&self, app: &AppHandle, window_label: &str) {
        let edge = self
            .inner
            .lock()
            .ok()
            .and_then(|g| g.windows.get(window_label).and_then(|rt| rt.dock_edge));
        let Some(edge) = edge else {
            return;
        };
        self.hide_docked_window(app, window_label, edge);
    }

    /// Expands a single docked window if it is currently in the hidden state.
    pub fn expand_window_if_hidden(
        &self,
        app: &AppHandle,
        window_label: &str,
        trigger: crate::telemetry::DockExpandTrigger,
    ) {
        let edge = self
            .inner
            .lock()
            .ok()
            .and_then(|g| {
                g.windows.get(window_label).and_then(|rt| {
                    if rt.visual_state == DockVisualState::Hidden {
                        rt.dock_edge
                    } else {
                        None
                    }
                })
            });
        let Some(edge) = edge else {
            return;
        };
        self.expand_docked_window(app, window_label, edge, trigger);
    }

    /// Expands all currently hidden docked windows (e.g. when user clicks "Show All Notes" in tray).
    pub fn expand_all_docked(&self, app: &AppHandle) {
        let targets: Vec<(String, DockEdge)> = self
            .inner
            .lock()
            .ok()
            .map(|g| {
                g.windows
                    .iter()
                    .filter_map(|(label, rt)| {
                        if rt.visual_state == DockVisualState::Hidden {
                            rt.dock_edge.map(|e| (label.clone(), e))
                        } else {
                            None
                        }
                    })
                    .collect()
            })
            .unwrap_or_default();

        for (window_label, edge) in targets {
            self.expand_docked_window(
                app,
                &window_label,
                edge,
                crate::telemetry::DockExpandTrigger::ShowAll,
            );
        }
    }

    /// Transitions a docked window into the hidden state (`Strip` edge peek or `Tag` bookmark
    /// handle) without altering its true `expanded_rect` or `.daynote/meta.json` coordinates.
    pub(super) fn hide_docked_window(&self, app: &AppHandle, window_label: &str, edge: DockEdge) {
        let Some(win) = app.get_webview_window(window_label) else {
            return;
        };
        let Some((win_rect, work_rect, scale)) = read_window_and_work_area(&win) else {
            return;
        };
        self.set_scale_factor(window_label, scale);

        let (ex, ey) = compute_expanded_position(win_rect, work_rect, edge);
        let current_exp = RectPx {
            x: ex,
            y: ey,
            width: win_rect.width,
            height: win_rect.height,
        };

        let (hide_mode, strip_width, peek_strip, exp_for_slide) = match self.inner.lock() {
            Ok(mut guard) => {
                let hide_mode = guard.hide_mode;
                let strip_width = guard.strip_width_logical;
                let peek_strip = guard.peek_strip_logical;
                let Some(rt) = guard.windows.get_mut(window_label) else {
                    return;
                };
                if rt.dock_edge != Some(edge) {
                    return;
                }
                if rt.visual_state == DockVisualState::Hidden && !rt.animating {
                    (hide_mode, strip_width, peek_strip, None)
                } else {
                    if rt.visual_state != DockVisualState::Hidden || rt.expanded_rect.is_none() {
                        rt.expanded_rect = Some(current_exp);
                    }
                    rt.hover_entered_at = None;
                    rt.selection_hold = false;
                    if hide_mode == DockHideMode::Tag {
                        rt.hidden_work_area = Some((work_rect, scale));
                    } else {
                        rt.hidden_work_area = None;
                        rt.handle_metrics = None;
                        rt.applied_handle_visual = None;
                    }
                    (
                        hide_mode,
                        strip_width,
                        peek_strip,
                        rt.expanded_rect.or(Some(current_exp)),
                    )
                }
            }
            Err(_) => return,
        };

        let Some(exp_rect) = exp_for_slide else {
            return;
        };

        match hide_mode {
            DockHideMode::Strip => {
                let (hx, hy) = compute_strip_hidden_position(
                    exp_rect,
                    work_rect,
                    edge,
                    scale,
                    strip_width,
                );
                platform::set_window_no_activate(&win, true);
                if !win.is_visible().unwrap_or(true) {
                    platform::show_window_no_activate(&win);
                    platform::apply_sticky_window_style(&win);
                }
                self.animate_to(
                    app,
                    window_label,
                    hx,
                    hy,
                    Some(edge),
                    DockVisualState::Hidden,
                );
            }
            DockHideMode::Tag => {
                let (hx, hy) = compute_hidden_position_with_peek(
                    exp_rect,
                    work_rect,
                    edge,
                    scale,
                    peek_strip,
                );
                self.animate_to(
                    app,
                    window_label,
                    hx,
                    hy,
                    Some(edge),
                    DockVisualState::Hidden,
                );
                #[cfg(not(target_os = "windows"))]
                self.recompute_stagger_slots(app, Some(edge));
            }
        }
    }

    /// Transitions a hidden docked window back to `Expanded`, removing any native edge handle
    /// and restoring its exact `expanded_rect`.
    pub(super) fn expand_docked_window(
        &self,
        app: &AppHandle,
        window_label: &str,
        edge: DockEdge,
        trigger: crate::telemetry::DockExpandTrigger,
    ) {
        let Some(win) = app.get_webview_window(window_label) else {
            return;
        };
        let (hide_mode, was_hidden, saved_exp, saved_hidden_work) = self
            .inner
            .lock()
            .ok()
            .map(|g| {
                let triple = g
                    .windows
                    .get(window_label)
                    .map(|rt| {
                        (
                            rt.visual_state == DockVisualState::Hidden,
                            rt.expanded_rect,
                            rt.hidden_work_area,
                        )
                    })
                    .unwrap_or((false, None, None));
                (g.hide_mode, triple.0, triple.1, triple.2)
            })
            .unwrap_or((DockHideMode::default(), false, None, None));

        let (win_rect, work_rect, scale) = match read_window_and_work_area(&win) {
            Some(tuple) => tuple,
            None => {
                let (Some(exp), Some((work, sc))) = (saved_exp, saved_hidden_work) else {
                    return;
                };
                (exp, work, sc)
            }
        };
        self.set_scale_factor(window_label, scale);

        let base_rect = saved_exp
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
        let (ex, ey) = compute_expanded_position(base_rect, work_rect, edge);
        let target_exp = RectPx {
            x: ex,
            y: ey,
            width: base_rect.width,
            height: base_rect.height,
        };

        if hide_mode == DockHideMode::Strip {
            let valid = if let Ok(mut guard) = self.inner.lock() {
                if let Some(rt) = guard.windows.get_mut(window_label) {
                    if rt.dock_edge != Some(edge) {
                        false
                    } else {
                        rt.expanded_rect = Some(target_exp);
                        rt.hidden_work_area = None;
                        rt.handle_metrics = None;
                        rt.applied_handle_visual = None;
                        rt.hover_entered_at = None;
                    rt.selection_hold = false;
                        rt.ignore_moved_until =
                            Some(Instant::now() + Duration::from_millis(POST_ANIM_IGNORE_MS));
                        true
                    }
                } else {
                    false
                }
            } else {
                false
            };
            if !valid {
                return;
            }
            platform::set_window_no_activate(&win, false);
            if !win.is_visible().unwrap_or(true) {
                let show_win = win.clone();
                let _ = app.run_on_main_thread(move || {
                    let _ = show_win.show();
                    platform::apply_sticky_window_style(&show_win);
                });
            }
            self.animate_to(
                app,
                window_label,
                ex,
                ey,
                Some(edge),
                DockVisualState::Expanded,
            );
            if was_hidden {
                crate::telemetry::record_event(
                    app,
                    crate::telemetry::TelemetryEvent::DockExpanded(
                        crate::telemetry::DockExpandedProps {
                            hide_mode: crate::telemetry::TelemetryDockHideMode::from(hide_mode),
                            trigger,
                        },
                    ),
                );
            }
            return;
        }

        #[cfg(target_os = "windows")]
        {
            let (was_animating, prev_state) = self
                .inner
                .lock()
                .ok()
                .and_then(|g| {
                    g.windows
                        .get(window_label)
                        .map(|rt| (rt.animating, rt.visual_state))
                })
                .unwrap_or((false, DockVisualState::Hidden));

            let valid = if let Ok(mut guard) = self.inner.lock() {
                if let Some(rt) = guard.windows.get_mut(window_label) {
                    if rt.dock_edge != Some(edge) {
                        false
                    } else {
                        rt.expanded_rect = Some(target_exp);
                        rt.hidden_work_area = None;
                        rt.handle_metrics = None;
                        rt.applied_handle_visual = None;
                        rt.hover_entered_at = None;
                    rt.selection_hold = false;
                        rt.ignore_moved_until =
                            Some(Instant::now() + Duration::from_millis(POST_ANIM_IGNORE_MS));
                        true
                    }
                } else {
                    false
                }
            } else {
                false
            };
            if !valid {
                return;
            }

            platform::set_window_no_activate(&win, false);
            let is_visible = win.is_visible().unwrap_or(false);
            let start_override =
                if !is_visible || (prev_state == DockVisualState::Hidden && !was_animating) {
                    let peek_strip = self.peek_strip_logical();
                    let (off_x, off_y) = compute_hidden_position_with_peek(
                        target_exp, work_rect, edge, scale, peek_strip,
                    );
                    let _ = win.set_position(PhysicalPosition::new(off_x, off_y));
                    platform::remove_dock_handle(app, window_label);
                    let show_win = win.clone();
                    let _ = app.run_on_main_thread(move || {
                        let _ = show_win.show();
                        platform::apply_sticky_window_style(&show_win);
                    });
                    Some((off_x, off_y))
                } else {
                    platform::remove_dock_handle(app, window_label);
                    None
                };

            self.animate_to_with_start(
                app,
                window_label,
                start_override,
                ex,
                ey,
                Some(edge),
                DockVisualState::Expanded,
            );
            self.recompute_stagger_slots(app, Some(edge));
            if was_hidden {
                crate::telemetry::record_event(
                    app,
                    crate::telemetry::TelemetryEvent::DockExpanded(
                        crate::telemetry::DockExpandedProps {
                            hide_mode: crate::telemetry::TelemetryDockHideMode::from(hide_mode),
                            trigger,
                        },
                    ),
                );
            }
        }

        #[cfg(not(target_os = "windows"))]
        {
            platform::remove_dock_handle(app, window_label);
            let valid = if let Ok(mut guard) = self.inner.lock() {
                if let Some(rt) = guard.windows.get_mut(window_label) {
                    if rt.dock_edge != Some(edge) {
                        false
                    } else {
                        rt.expanded_rect = Some(target_exp);
                        rt.hidden_work_area = None;
                        rt.handle_metrics = None;
                        rt.applied_handle_visual = None;
                        rt.hover_entered_at = None;
                        rt.selection_hold = false;
                        true
                    }
                } else {
                    false
                }
            } else {
                false
            };
            if !valid {
                return;
            }
            self.animate_to(app, window_label, ex, ey, Some(edge), DockVisualState::Expanded);
            self.recompute_stagger_slots(app, Some(edge));
            if was_hidden {
                crate::telemetry::record_event(
                    app,
                    crate::telemetry::TelemetryEvent::DockExpanded(
                        crate::telemetry::DockExpandedProps {
                            hide_mode: crate::telemetry::TelemetryDockHideMode::from(hide_mode),
                            trigger,
                        },
                    ),
                );
            }
        }
    }

}
