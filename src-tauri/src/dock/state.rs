use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use daynote_core::DockEdge;
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, WebviewWindow};

use crate::platform;
use crate::settings::DockHideMode;
use crate::windows::{MergePreviewPayload, MERGE_PREVIEW_EVENT};

use super::geometry::{
    compute_expanded_position, compute_strip_hidden_position, is_cursor_in_strip_trigger_zone,
};
use super::handle::{is_cursor_in_tag_trigger_zone, preferred_handle_slot_for_rect};
use super::io::{read_window_and_work_area, read_window_rect};
use super::types::{should_expand_on_focus, DockStatePayload, DockVisualState, RectPx};
use super::{
    DOCK_STATE_EVENT, HANDLE_LENGTH_LOGICAL, MAX_HANDLE_LENGTH_LOGICAL, MAX_PEEK_STRIP_LOGICAL,
    MAX_STRIP_WIDTH_LOGICAL, MIN_HANDLE_LENGTH_LOGICAL, MIN_PEEK_STRIP_LOGICAL,
    MIN_STRIP_WIDTH_LOGICAL, PEEK_STRIP_LOGICAL, POST_ANIM_IGNORE_MS, POST_REVEAL_IGNORE_MS,
    SELF_HEAL_BASE_BACKOFF_MS, SELF_HEAL_MAX_BACKOFF_MS, STRIP_WIDTH_LOGICAL,
};

#[derive(Debug, Clone)]
pub(super) struct NoteWindowRuntime {
    pub(super) active_note_id: String,
    pub(super) tab_count: usize,
    pub(super) dock_edge: Option<DockEdge>,
    pub(super) visual_state: DockVisualState,
    pub(super) pinned: bool,
    pub(super) collapsed: bool,
    pub(super) auto_hide_paused: bool,
    pub(super) effective_topmost: bool,
    pub(super) revealed: bool,
    pub(super) last_scale_factor: f64,
    pub(super) last_known_rect: Option<RectPx>,
    pub(super) latest_moved_pos: Option<PhysicalPosition<i32>>,
    pub(super) last_move_event_at: Option<Instant>,
    pub(super) last_resize_event_at: Option<Instant>,
    pub(super) active_merge_target: Option<String>,
    pub(super) expanded_rect: Option<RectPx>,
    pub(super) hidden_work_area: Option<(RectPx, f64)>,
    pub(super) handle_slot: Option<(i32, i32)>,
    pub(super) handle_metrics: Option<(f64, f64, f64)>,
    pub(super) applied_handle_visual: Option<platform::DockHandleVisual>,
    pub(super) animating: bool,
    pub(super) anim_gen: u64,
    pub(super) ignore_moved_until: Option<Instant>,
    pub(super) last_user_move_at: Option<Instant>,
    pub(super) user_drag_detected: bool,
    pub(super) mouse_left_at: Option<Instant>,
    pub(super) hover_entered_at: Option<Instant>,
    pub(super) last_typing_at: Option<Instant>,
    pub(super) hold_open: bool,
    pub(super) selection_hold: bool,
}

/// Per-window backoff state for hidden-position self-healing. Kept on the coordinator
/// thread so repeated OS clamping cannot turn into a continuous reposition/restyle storm.
#[derive(Debug, Clone, Copy)]
pub(super) struct HiddenHealState {
    pub(super) attempts: u32,
    pub(super) next_attempt_at: Instant,
    pub(super) last_style_at: Option<Instant>,
}

impl HiddenHealState {
    pub(super) fn delay_for_attempt(attempts: u32) -> Duration {
        let exponent = attempts.saturating_sub(1).min(4);
        let delay_ms = SELF_HEAL_BASE_BACKOFF_MS
            .saturating_mul(1u64 << exponent)
            .min(SELF_HEAL_MAX_BACKOFF_MS);
        Duration::from_millis(delay_ms)
    }
}

pub(super) struct DockInner {
    pub(super) windows: HashMap<String, NoteWindowRuntime>,
    pub(super) hide_mode: DockHideMode,
    pub(super) strip_width_logical: f64,
    pub(super) peek_strip_logical: f64,
    pub(super) handle_length_logical: f64,
}

impl Default for DockInner {
    fn default() -> Self {
        Self {
            windows: HashMap::new(),
            hide_mode: DockHideMode::Strip,
            strip_width_logical: STRIP_WIDTH_LOGICAL,
            peek_strip_logical: PEEK_STRIP_LOGICAL,
            handle_length_logical: HANDLE_LENGTH_LOGICAL,
        }
    }
}

#[derive(Clone, Default)]
pub struct DockManager {
    pub(super) inner: Arc<Mutex<DockInner>>,
}

impl DockManager {
    #[allow(dead_code)]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_dock_settings(
        hide_mode: DockHideMode,
        strip_width_logical: f64,
        peek_strip_logical: f64,
        handle_length_logical: f64,
    ) -> Self {
        Self {
            inner: Arc::new(Mutex::new(DockInner {
                windows: HashMap::new(),
                hide_mode,
                strip_width_logical: strip_width_logical
                    .clamp(MIN_STRIP_WIDTH_LOGICAL, MAX_STRIP_WIDTH_LOGICAL),
                peek_strip_logical: peek_strip_logical
                    .clamp(MIN_PEEK_STRIP_LOGICAL, MAX_PEEK_STRIP_LOGICAL),
                handle_length_logical: handle_length_logical
                    .clamp(MIN_HANDLE_LENGTH_LOGICAL, MAX_HANDLE_LENGTH_LOGICAL),
            })),
        }
    }

    #[allow(dead_code)]
    pub fn with_peek_width(peek_strip_logical: f64) -> Self {
        Self::with_dock_settings(
            DockHideMode::default(),
            STRIP_WIDTH_LOGICAL,
            peek_strip_logical,
            HANDLE_LENGTH_LOGICAL,
        )
    }

    pub fn hide_mode(&self) -> DockHideMode {
        self.inner
            .lock()
            .map(|g| g.hide_mode)
            .unwrap_or_default()
    }

    #[allow(dead_code)]
    pub fn strip_width_logical(&self) -> f64 {
        self.inner
            .lock()
            .map(|g| g.strip_width_logical)
            .unwrap_or(STRIP_WIDTH_LOGICAL)
    }

    #[allow(dead_code)]
    pub fn peek_strip_logical(&self) -> f64 {
        self.inner
            .lock()
            .map(|g| g.peek_strip_logical)
            .unwrap_or(PEEK_STRIP_LOGICAL)
    }

    #[allow(dead_code)]
    pub fn handle_length_logical(&self) -> f64 {
        self.inner
            .lock()
            .map(|g| g.handle_length_logical)
            .unwrap_or(HANDLE_LENGTH_LOGICAL)
    }

    /// Switches between classic edge-strip (`Strip`) and floating bookmark-tag (`Tag`) hiding
    /// in real time, migrating every currently hidden and expanded docked window immediately.
    pub fn set_hide_mode(&self, app: &AppHandle, mode: DockHideMode) {
        let (strip_width, hidden_windows, expanded_windows) = match self.inner.lock() {
            Ok(mut guard) => {
                if guard.hide_mode == mode {
                    return;
                }
                guard.hide_mode = mode;
                let mut hidden = Vec::new();
                let mut expanded = Vec::new();
                for (label, rt) in &guard.windows {
                    if !rt.revealed {
                        continue;
                    }
                    let Some(edge) = rt.dock_edge else {
                        continue;
                    };
                    match rt.visual_state {
                        DockVisualState::Hidden => {
                            hidden.push((
                                label.clone(),
                                edge,
                                rt.expanded_rect,
                                rt.hidden_work_area,
                                rt.active_note_id.clone(),
                                rt.auto_hide_paused,
                            ));
                        }
                        DockVisualState::Expanded => {
                            expanded.push((
                                label.clone(),
                                edge,
                                rt.active_note_id.clone(),
                                rt.auto_hide_paused,
                            ));
                        }
                        DockVisualState::Normal => {}
                    }
                }
                (guard.strip_width_logical, hidden, expanded)
            }
            Err(_) => return,
        };

        crate::telemetry::record_event(
            app,
            crate::telemetry::TelemetryEvent::DockHideModeChanged(
                crate::telemetry::DockHideModeChangedProps {
                    hide_mode: crate::telemetry::TelemetryDockHideMode::from(mode),
                },
            ),
        );

        let now = Instant::now();
        match mode {
            DockHideMode::Strip => {
                platform::clear_all_dock_handles(app);
                for (label, edge, saved_exp, saved_hidden_work, active_note_id, auto_hide_paused) in
                    hidden_windows
                {
                    let Some(win) = app.get_webview_window(&label) else {
                        continue;
                    };
                    let geometry = match (saved_exp, saved_hidden_work) {
                        (Some(exp), Some((work, sc))) => Some((exp, work, sc)),
                        _ => read_window_and_work_area(&win).map(|(win_rect, work, sc)| {
                            let exp = saved_exp
                                .map(|e| RectPx {
                                    x: e.x,
                                    y: e.y,
                                    width: if win_rect.width > 0 {
                                        win_rect.width
                                    } else {
                                        e.width
                                    },
                                    height: if win_rect.height > 0 {
                                        win_rect.height
                                    } else {
                                        e.height
                                    },
                                })
                                .unwrap_or(win_rect);
                            (exp, work, sc)
                        }),
                    };
                    let Some((exp_rect, work_rect, scale)) = geometry else {
                        continue;
                    };

                    let (hx, hy) = compute_strip_hidden_position(
                        exp_rect,
                        work_rect,
                        edge,
                        scale,
                        strip_width,
                    );
                    if let Ok(mut guard) = self.inner.lock() {
                        if guard.hide_mode != DockHideMode::Strip {
                            continue;
                        }
                        if let Some(rt) = guard.windows.get_mut(&label) {
                            if rt.visual_state != DockVisualState::Hidden
                                || rt.dock_edge != Some(edge)
                            {
                                continue;
                            }
                            rt.applied_handle_visual = None;
                            rt.handle_metrics = None;
                            rt.handle_slot = None;
                            rt.hidden_work_area = None;
                            rt.hover_entered_at = None;
                    rt.selection_hold = false;
                            rt.ignore_moved_until =
                                Some(now + Duration::from_millis(POST_ANIM_IGNORE_MS));
                        }
                    }

                    let _ = win.set_position(PhysicalPosition::new(hx, hy));
                    platform::set_window_no_activate(&win, true);
                    platform::show_window_no_activate(&win);
                    platform::apply_sticky_window_style(&win);
                    if !platform::is_fullscreen_app_active() {
                        let _ = platform::ensure_window_topmost_no_activate(&win);
                    }
                    if let Some(updated_rect) = read_window_rect(&win) {
                        if let Ok(mut guard) = self.inner.lock() {
                            if let Some(rt) = guard.windows.get_mut(&label) {
                                if rt.visual_state == DockVisualState::Hidden {
                                    rt.last_known_rect = Some(updated_rect);
                                }
                            }
                        }
                    }

                    let _ = app.emit_to(
                        &label,
                        DOCK_STATE_EVENT,
                        DockStatePayload {
                            window_label: label.clone(),
                            note_id: active_note_id,
                            dock_edge: Some(edge),
                            visual_state: DockVisualState::Hidden,
                            auto_hide_paused,
                            dock_hide_mode: DockHideMode::Strip,
                            handle_offset: None,
                            handle_length: None,
                            handle_thickness: None,
                        },
                    );
                }
            }
            DockHideMode::Tag => {
                for (label, edge, saved_exp, _, _, _) in &hidden_windows {
                    let Some(win) = app.get_webview_window(label) else {
                        continue;
                    };
                    let Some((win_rect, work_rect, scale)) = read_window_and_work_area(&win) else {
                        continue;
                    };
                    let (ex, ey) = compute_expanded_position(
                        saved_exp.unwrap_or(win_rect),
                        work_rect,
                        *edge,
                    );
                    let exp_rect = RectPx {
                        x: ex,
                        y: ey,
                        width: if win_rect.width > 0 {
                            win_rect.width
                        } else {
                            saved_exp.map_or(win_rect.width, |e| e.width)
                        },
                        height: if win_rect.height > 0 {
                            win_rect.height
                        } else {
                            saved_exp.map_or(win_rect.height, |e| e.height)
                        },
                    };
                    if let Ok(mut guard) = self.inner.lock() {
                        if let Some(rt) = guard.windows.get_mut(label) {
                            if rt.visual_state == DockVisualState::Hidden {
                                if rt.expanded_rect.is_none() {
                                    rt.expanded_rect = Some(exp_rect);
                                }
                                rt.hidden_work_area = Some((work_rect, scale));
                                rt.applied_handle_visual = None;
                                rt.handle_metrics = None;
                                rt.hover_entered_at = None;
                    rt.selection_hold = false;
                            }
                        }
                    }
                }

                self.recompute_stagger_slots(app, None);

                #[cfg(target_os = "windows")]
                for (label, edge, _, _, _, _) in &hidden_windows {
                    let still_hidden_tag = self
                        .inner
                        .lock()
                        .ok()
                        .and_then(|g| {
                            if g.hide_mode != DockHideMode::Tag {
                                return Some(false);
                            }
                            g.windows.get(label).map(|rt| {
                                rt.visual_state == DockVisualState::Hidden
                                    && rt.dock_edge == Some(*edge)
                            })
                        })
                        .unwrap_or(false);
                    if still_hidden_tag {
                        if let Some(win) = app.get_webview_window(label) {
                            platform::set_window_no_activate(&win, false);
                            platform::hide_window(&win);
                        }
                    }
                }
            }
        }

        for (label, edge, active_note_id, auto_hide_paused) in expanded_windows {
            let _ = app.emit_to(
                &label,
                DOCK_STATE_EVENT,
                DockStatePayload {
                    window_label: label.clone(),
                    note_id: active_note_id,
                    dock_edge: Some(edge),
                    visual_state: DockVisualState::Expanded,
                    auto_hide_paused,
                    dock_hide_mode: mode,
                    handle_offset: None,
                    handle_length: None,
                    handle_thickness: None,
                },
            );
        }
    }

    /// Updates the logical exposed strip width for `Strip` mode and immediately repositions
    /// all currently hidden docked windows when `Strip` mode is active.
    pub fn set_strip_width_logical(&self, app: &AppHandle, strip_width_logical: f64) {
        let clamped = strip_width_logical.clamp(MIN_STRIP_WIDTH_LOGICAL, MAX_STRIP_WIDTH_LOGICAL);
        let (is_strip, hidden_targets) = match self.inner.lock() {
            Ok(mut guard) => {
                guard.strip_width_logical = clamped;
                let is_strip = guard.hide_mode == DockHideMode::Strip;
                let targets = if is_strip {
                    guard
                        .windows
                        .iter()
                        .filter_map(|(label, rt)| {
                            if rt.revealed
                                && !rt.animating
                                && rt.visual_state == DockVisualState::Hidden
                            {
                                rt.dock_edge.map(|edge| {
                                    (
                                        label.clone(),
                                        edge,
                                        rt.expanded_rect,
                                        rt.active_note_id.clone(),
                                        rt.auto_hide_paused,
                                    )
                                })
                            } else {
                                None
                            }
                        })
                        .collect()
                } else {
                    Vec::new()
                };
                (is_strip, targets)
            }
            Err(_) => return,
        };

        if !is_strip {
            return;
        }

        let now = Instant::now();
        for (label, edge, saved_exp, active_note_id, auto_hide_paused) in hidden_targets {
            let Some(win) = app.get_webview_window(&label) else {
                continue;
            };
            let Some((win_rect, work_rect, scale)) = read_window_and_work_area(&win) else {
                continue;
            };
            let exp_rect = saved_exp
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
            let (hx, hy) =
                compute_strip_hidden_position(exp_rect, work_rect, edge, scale, clamped);
            if let Ok(mut guard) = self.inner.lock() {
                if guard.hide_mode != DockHideMode::Strip {
                    continue;
                }
                if let Some(rt) = guard.windows.get_mut(&label) {
                    if rt.visual_state != DockVisualState::Hidden
                        || rt.dock_edge != Some(edge)
                    {
                        continue;
                    }
                    rt.ignore_moved_until =
                        Some(now + Duration::from_millis(POST_ANIM_IGNORE_MS));
                }
            }
            let _ = win.set_position(PhysicalPosition::new(hx, hy));
            if let Some(updated_rect) = read_window_rect(&win) {
                if let Ok(mut guard) = self.inner.lock() {
                    if let Some(rt) = guard.windows.get_mut(&label) {
                        if rt.visual_state == DockVisualState::Hidden {
                            rt.last_known_rect = Some(updated_rect);
                        }
                    }
                }
            }
            let _ = app.emit_to(
                &label,
                DOCK_STATE_EVENT,
                DockStatePayload {
                    window_label: label.clone(),
                    note_id: active_note_id,
                    dock_edge: Some(edge),
                    visual_state: DockVisualState::Hidden,
                    auto_hide_paused,
                    dock_hide_mode: DockHideMode::Strip,
                    handle_offset: None,
                    handle_length: None,
                    handle_thickness: None,
                },
            );
        }
    }

    /// Updates the logical tag thickness for docked-hidden windows in `Tag` mode and immediately
    /// refreshes every currently hidden window's handle visual and payload.
    pub fn set_peek_strip_logical(&self, app: &AppHandle, peek_strip_logical: f64) {
        let clamped = peek_strip_logical.clamp(MIN_PEEK_STRIP_LOGICAL, MAX_PEEK_STRIP_LOGICAL);
        let is_tag = if let Ok(mut guard) = self.inner.lock() {
            guard.peek_strip_logical = clamped;
            guard.hide_mode == DockHideMode::Tag
        } else {
            false
        };
        if is_tag {
            self.recompute_stagger_slots(app, None);
        }
    }

    /// Updates the logical tag length for docked-hidden windows in `Tag` mode and immediately
    /// re-staggers and refreshes every currently hidden window.
    pub fn set_handle_length(&self, app: &AppHandle, length_logical: f64) {
        let clamped = length_logical.clamp(MIN_HANDLE_LENGTH_LOGICAL, MAX_HANDLE_LENGTH_LOGICAL);
        let is_tag = if let Ok(mut guard) = self.inner.lock() {
            guard.handle_length_logical = clamped;
            guard.hide_mode == DockHideMode::Tag
        } else {
            false
        };
        if is_tag {
            self.recompute_stagger_slots(app, None);
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn register_window(
        &self,
        window_label: &str,
        active_note_id: &str,
        tab_count: usize,
        dock_edge: Option<DockEdge>,
        pinned: bool,
        collapsed: bool,
        initial_rect: Option<RectPx>,
    ) {
        let visual_state = if dock_edge.is_some() {
            DockVisualState::Expanded
        } else {
            DockVisualState::Normal
        };
        if let Ok(mut guard) = self.inner.lock() {
            guard.windows.insert(
                window_label.to_string(),
                NoteWindowRuntime {
                    active_note_id: active_note_id.to_string(),
                    tab_count: tab_count.max(1),
                    dock_edge,
                    visual_state,
                    pinned,
                    collapsed,
                    auto_hide_paused: false,
                    effective_topmost: pinned || dock_edge.is_some(),
                    revealed: false,
                    last_scale_factor: 1.0,
                    last_known_rect: initial_rect,
                    latest_moved_pos: None,
                    last_move_event_at: None,
                    last_resize_event_at: None,
                    active_merge_target: None,
                    expanded_rect: if dock_edge.is_some() {
                        initial_rect
                    } else {
                        None
                    },
                    hidden_work_area: None,
                    handle_slot: None,
                    handle_metrics: None,
                    applied_handle_visual: None,
                    animating: false,
                    anim_gen: 0,
                    ignore_moved_until: Some(
                        Instant::now() + Duration::from_millis(POST_REVEAL_IGNORE_MS),
                    ),
                    last_user_move_at: None,
                    user_drag_detected: false,
                    mouse_left_at: None,
                    hover_entered_at: None,
                    last_typing_at: None,
                    hold_open: false,
                    selection_hold: false,
                },
            );
        }
    }

    pub fn sync_window_tab_metadata(
        &self,
        window_label: &str,
        active_note_id: &str,
        tab_count: usize,
    ) {
        if let Ok(mut guard) = self.inner.lock() {
            if let Some(rt) = guard.windows.get_mut(window_label) {
                rt.active_note_id = active_note_id.to_string();
                rt.tab_count = tab_count.max(1);
            }
        }
    }

    pub fn set_scale_factor(&self, window_label: &str, scale: f64) {
        let safe_scale = if scale.is_finite() && scale > 0.1 {
            scale
        } else {
            1.0
        };
        if let Ok(mut guard) = self.inner.lock() {
            if let Some(rt) = guard.windows.get_mut(window_label) {
                rt.last_scale_factor = safe_scale;
            }
        }
    }

    pub fn is_revealed(&self, window_label: &str) -> bool {
        self.inner
            .lock()
            .ok()
            .and_then(|g| g.windows.get(window_label).map(|rt| rt.revealed))
            .unwrap_or(false)
    }

    pub fn is_docked_hidden(&self, window_label: &str) -> bool {
        self.inner
            .lock()
            .ok()
            .and_then(|g| {
                g.windows.get(window_label).map(|rt| {
                    rt.revealed
                        && rt.dock_edge.is_some()
                        && rt.visual_state == DockVisualState::Hidden
                })
            })
            .unwrap_or(false)
    }

    /// Refreshes the native edge-tag visual if `window_label` is currently docked and hidden
    /// in `Tag` mode (e.g. after note color or multi-tab list changes).
    pub fn refresh_window_handle(&self, app: &AppHandle, window_label: &str) {
        let edge = self.inner.lock().ok().and_then(|g| {
            if g.hide_mode != DockHideMode::Tag {
                return None;
            }
            g.windows.get(window_label).and_then(|rt| {
                if rt.revealed && rt.visual_state == DockVisualState::Hidden {
                    rt.dock_edge
                } else {
                    None
                }
            })
        });
        if let Some(edge) = edge {
            self.recompute_stagger_slots(app, Some(edge));
        }
    }

    /// Marks the window as revealed (idempotent). Returns `true` on the first transition
    /// from hidden-during-boot to visible, seeding `last_known_rect` and resetting grace timers.
    pub fn mark_revealed(&self, window_label: &str, rect: Option<RectPx>, scale: f64) -> bool {
        let safe_scale = if scale.is_finite() && scale > 0.1 {
            scale
        } else {
            1.0
        };
        if let Ok(mut guard) = self.inner.lock() {
            if let Some(rt) = guard.windows.get_mut(window_label) {
                let first_time = !rt.revealed;
                rt.revealed = true;
                rt.last_scale_factor = safe_scale;
                if let Some(r) = rect {
                    if !rt.animating {
                        rt.last_known_rect = Some(r);
                        if rt.dock_edge.is_some() && rt.visual_state != DockVisualState::Hidden {
                            rt.expanded_rect = Some(r);
                        }
                    }
                }
                if first_time {
                    rt.ignore_moved_until =
                        Some(Instant::now() + Duration::from_millis(POST_REVEAL_IGNORE_MS));
                    rt.last_user_move_at = None;
                    rt.user_drag_detected = false;
                    rt.latest_moved_pos = None;
                    rt.mouse_left_at = None;
                    rt.hover_entered_at = None;
                    rt.selection_hold = false;
                }
                return first_time;
            }
        }
        false
    }

    pub fn set_last_known_rect(&self, window_label: &str, rect: RectPx) {
        if let Ok(mut guard) = self.inner.lock() {
            if let Some(rt) = guard.windows.get_mut(window_label) {
                rt.last_known_rect = Some(rect);
                if rt.dock_edge.is_some() && rt.visual_state != DockVisualState::Hidden {
                    rt.expanded_rect = Some(rect);
                }
            }
        }
    }

    pub fn unregister_window(&self, window_label: &str) -> Option<DockEdge> {
        let mut guard = self.inner.lock().ok()?;
        for rt in guard.windows.values_mut() {
            if rt.active_merge_target.as_deref() == Some(window_label) {
                rt.active_merge_target = None;
            }
        }
        guard
            .windows
            .remove(window_label)
            .and_then(|rt| rt.dock_edge)
    }

    /// Unregisters a sticky window, removes any active native dock handle and merge preview,
    /// and asynchronously re-staggers remaining docked handles along its former edge.
    pub fn unregister_window_and_rebalance(&self, app: &AppHandle, window_label: &str) {
        platform::remove_dock_handle(app, window_label);
        let stale_preview_target = self
            .inner
            .lock()
            .ok()
            .and_then(|g| g.windows.get(window_label).and_then(|rt| rt.active_merge_target.clone()));
        if let Some(target_label) = stale_preview_target {
            let _ = app.emit_to(
                &target_label,
                MERGE_PREVIEW_EVENT,
                MergePreviewPayload {
                    active: false,
                    incoming_count: 0,
                },
            );
        }
        if let Some(old_edge) = self.unregister_window(window_label) {
            let manager = self.clone();
            let app_handle = app.clone();
            thread::spawn(move || {
                manager.recompute_stagger_slots(&app_handle, Some(old_edge));
            });
        }
    }

    /// Expands a hidden docked window when the user directly clicks its visible edge strip/tag,
    /// while ignoring passive OS focus transfers (such as minimizing another foreground window).
    pub fn on_window_focused(&self, app: &AppHandle, window_label: &str) {
        let candidate = self.inner.lock().ok().and_then(|g| {
            let rt = g.windows.get(window_label)?;
            if !rt.revealed || rt.visual_state != DockVisualState::Hidden {
                return None;
            }
            let edge = rt.dock_edge?;
            Some((
                edge,
                g.hide_mode,
                g.strip_width_logical,
                g.peek_strip_logical,
                g.handle_length_logical,
                rt.expanded_rect,
                rt.hidden_work_area,
                rt.handle_slot,
                rt.visual_state,
            ))
        });

        let Some((
            edge,
            hide_mode,
            strip_width,
            peek_strip,
            handle_length,
            saved_exp,
            saved_hidden_work,
            handle_slot,
            visual_state,
        )) = candidate
        else {
            return;
        };

        let manager = self.clone();
        let app_handle = app.clone();
        let label_owned = window_label.to_string();
        thread::spawn(move || {
            let cursor_in_trigger = match app_handle.cursor_position().ok() {
                Some(cursor_pos) => {
                    let geom = app_handle
                        .get_webview_window(&label_owned)
                        .and_then(|win| read_window_and_work_area(&win))
                        .or_else(|| {
                            let (exp, (work, sc)) = (saved_exp?, saved_hidden_work?);
                            Some((exp, work, sc))
                        });
                    match geom {
                        Some((win_rect, work_rect, scale)) => match hide_mode {
                            DockHideMode::Strip => is_cursor_in_strip_trigger_zone(
                                cursor_pos.x,
                                cursor_pos.y,
                                win_rect,
                                work_rect,
                                edge,
                                scale,
                                strip_width,
                            ),
                            DockHideMode::Tag => {
                                let exp_rect = saved_exp.unwrap_or(win_rect);
                                let (slot_start, slot_len) = handle_slot.unwrap_or_else(|| {
                                    preferred_handle_slot_for_rect(
                                        exp_rect,
                                        edge,
                                        scale,
                                        handle_length,
                                    )
                                });
                                is_cursor_in_tag_trigger_zone(
                                    cursor_pos.x,
                                    cursor_pos.y,
                                    slot_start,
                                    slot_len,
                                    work_rect,
                                    edge,
                                    scale,
                                    peek_strip,
                                )
                            }
                        },
                        None => false,
                    }
                }
                None => false,
            };

            if should_expand_on_focus(visual_state, Some(edge), cursor_in_trigger) {
                manager.expand_docked_window(
                    &app_handle,
                    &label_owned,
                    edge,
                    crate::telemetry::DockExpandTrigger::Hover,
                );
            }
        });
    }

    pub fn clear_all(&self, app: &AppHandle) {
        platform::clear_all_dock_handles(app);
        let labels: Vec<String> = if let Ok(mut guard) = self.inner.lock() {
            guard.windows.drain().map(|(label, _)| label).collect()
        } else {
            Vec::new()
        };
        for label in labels {
            if let Some(win) = app.get_webview_window(&label) {
                platform::set_window_no_activate(&win, false);
            }
        }
    }

    /// Updates `always_on_top` only when the effective topmost flag actually changed,
    /// avoiding redundant `SetWindowPos(HWND_TOPMOST / HWND_NOTOPMOST)` calls on Windows.
    pub(super) fn sync_effective_topmost(&self, window_label: &str, win: &WebviewWindow, desired: bool) {
        let should_apply = self
            .inner
            .lock()
            .ok()
            .and_then(|mut guard| {
                let rt = guard.windows.get_mut(window_label)?;
                if rt.effective_topmost == desired {
                    Some(false)
                } else {
                    rt.effective_topmost = desired;
                    Some(true)
                }
            })
            .unwrap_or(false);

        if should_apply {
            let _ = win.set_always_on_top(desired);
            platform::apply_tool_window_style(win);
        }
    }

    pub fn update_flags(
        &self,
        app: &AppHandle,
        window_label: &str,
        pinned: Option<bool>,
        collapsed: Option<bool>,
    ) {
        let desired_topmost = if let Ok(mut guard) = self.inner.lock() {
            if let Some(rt) = guard.windows.get_mut(window_label) {
                if let Some(p) = pinned {
                    rt.pinned = p;
                }
                if let Some(c) = collapsed {
                    rt.collapsed = c;
                    rt.ignore_moved_until = Some(Instant::now() + Duration::from_millis(300));
                }
                Some(rt.pinned || rt.dock_edge.is_some())
            } else {
                None
            }
        } else {
            None
        };

        if let Some(topmost) = desired_topmost {
            if let Some(win) = app.get_webview_window(window_label) {
                self.sync_effective_topmost(window_label, &win, topmost);
            }
        }
    }

    pub fn on_window_unfocused(&self, window_label: &str) {
        if let Ok(mut guard) = self.inner.lock() {
            if let Some(rt) = guard.windows.get_mut(window_label) {
                rt.selection_hold = false;
            }
        }
    }

    pub fn notify_activity(
        &self,
        window_label: &str,
        typing: bool,
        hold_open: Option<bool>,
        selection_hold: Option<bool>,
    ) {
        if let Ok(mut guard) = self.inner.lock() {
            if let Some(rt) = guard.windows.get_mut(window_label) {
                if typing {
                    rt.last_typing_at = Some(Instant::now());
                }
                if let Some(hold) = hold_open {
                    rt.hold_open = hold;
                }
                if let Some(selection) = selection_hold {
                    rt.selection_hold = selection;
                }
                if typing || hold_open == Some(true) || selection_hold == Some(true) {
                    rt.mouse_left_at = None;
                }
            }
        }
    }

    pub fn on_window_moved(&self, window_label: &str, pos: PhysicalPosition<i32>) {
        // On Windows, verify the primary mouse button is held so passive OS moves (account switch,
        // lock screen, display topology/DPI shifts) never masquerade as an intentional user drag.
        let mouse_down = if cfg!(target_os = "windows") {
            platform::is_primary_mouse_down()
        } else {
            true
        };
        self.on_window_moved_with_mouse_state(window_label, pos, mouse_down);
    }

    pub(crate) fn on_window_moved_with_mouse_state(
        &self,
        window_label: &str,
        pos: PhysicalPosition<i32>,
        mouse_down: bool,
    ) {
        let now = Instant::now();
        if let Ok(mut guard) = self.inner.lock() {
            if let Some(rt) = guard.windows.get_mut(window_label) {
                if !rt.revealed || rt.animating {
                    return;
                }
                if rt.visual_state == DockVisualState::Hidden {
                    return;
                }
                if let Some(until) = rt.ignore_moved_until {
                    if now < until {
                        // Record real user drags during post-animation/reveal ignore windows
                        // and defer settlement evaluation until the ignore window expires.
                        if mouse_down {
                            rt.latest_moved_pos = Some(pos);
                            rt.last_move_event_at = Some(until);
                            rt.last_user_move_at = Some(until);
                            rt.user_drag_detected = true;
                        }
                        return;
                    }
                }
                rt.latest_moved_pos = Some(pos);
                rt.last_move_event_at = Some(now);
                rt.last_user_move_at = Some(now);
                if mouse_down {
                    rt.user_drag_detected = true;
                }
            }
        }
    }

    pub fn on_window_resized(&self, window_label: &str) {
        let now = Instant::now();
        if let Ok(mut guard) = self.inner.lock() {
            if let Some(rt) = guard.windows.get_mut(window_label) {
                if !rt.revealed || rt.animating {
                    return;
                }
                if rt.visual_state == DockVisualState::Hidden {
                    return;
                }
                if let Some(until) = rt.ignore_moved_until {
                    if now < until {
                        if platform::is_primary_mouse_down() {
                            rt.last_resize_event_at = Some(until);
                            rt.last_user_move_at = Some(until);
                        }
                        return;
                    }
                }
                rt.last_resize_event_at = Some(now);
                rt.last_user_move_at = Some(now);
            }
        }
    }

    #[allow(dead_code)]
    pub fn on_window_moved_or_resized(&self, window_label: &str) {
        self.on_window_resized(window_label);
    }

    pub fn get_dock_state(&self, window_label: &str) -> DockStatePayload {
        if let Ok(guard) = self.inner.lock() {
            let hide_mode = guard.hide_mode;
            if let Some(rt) = guard.windows.get(window_label) {
                let (handle_offset, handle_length, handle_thickness) =
                    if hide_mode == DockHideMode::Tag && rt.visual_state == DockVisualState::Hidden
                    {
                        match rt.handle_metrics {
                            Some((off, len, thick)) => (Some(off), Some(len), Some(thick)),
                            None => (None, None, None),
                        }
                    } else {
                        (None, None, None)
                    };
                return DockStatePayload {
                    window_label: window_label.to_string(),
                    note_id: rt.active_note_id.clone(),
                    dock_edge: rt.dock_edge,
                    visual_state: rt.visual_state,
                    auto_hide_paused: rt.auto_hide_paused,
                    dock_hide_mode: hide_mode,
                    handle_offset,
                    handle_length,
                    handle_thickness,
                };
            }
            return DockStatePayload {
                window_label: window_label.to_string(),
                note_id: window_label.to_string(),
                dock_edge: None,
                visual_state: DockVisualState::Normal,
                auto_hide_paused: false,
                dock_hide_mode: hide_mode,
                handle_offset: None,
                handle_length: None,
                handle_thickness: None,
            };
        }
        DockStatePayload {
            window_label: window_label.to_string(),
            note_id: window_label.to_string(),
            dock_edge: None,
            visual_state: DockVisualState::Normal,
            auto_hide_paused: false,
            dock_hide_mode: DockHideMode::default(),
            handle_offset: None,
            handle_length: None,
            handle_thickness: None,
        }
    }

}
