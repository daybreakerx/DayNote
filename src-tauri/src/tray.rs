use std::collections::HashSet;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use daynote_core::{NoteColor, NotePatch, TabGroupPatch};
use serde::Serialize;
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::window::Color;
use tauri::{
    AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, Rect, WebviewUrl, WindowEvent,
};

use crate::commands::AppState;
use crate::dock::{read_window_and_work_area, DockManager, RectPx};
use crate::platform;
use crate::settings::{SettingsManager, ShortcutConfig};
use crate::updater::UpdaterManager;
use crate::windows::{
    close_all_note_windows, close_note_window, close_window_by_label, emit_window_tabs_changed,
    focus_or_defer_reveal, open_group_window, open_note_window, restore_visible_windows,
    webview_window_builder, WindowHost, WindowRegistry,
};

pub const TRAY_MENU_LABEL: &str = "tray-menu";
pub const TRAY_PREVIEW_LABEL: &str = "tray-preview";
pub const TRAY_REFRESH_EVENT: &str = "daynote://tray-refresh";
pub const TRAY_PREVIEW_EVENT: &str = "daynote://tray-preview";

pub const TRAY_MENU_WIDTH: f64 = 308.0;
pub const TRAY_MENU_BASE_HEIGHT: f64 = 300.0;
pub const TRAY_MENU_MAX_HEIGHT: f64 = 510.0;

pub const TRAY_PREVIEW_WIDTH: f64 = 264.0;
pub const TRAY_PREVIEW_HEIGHT: f64 = 216.0;

const NOTE_ITEM_HEIGHT: f64 = 30.0;
const TRAY_PREVIEW_GAP_LOGICAL: f64 = 8.0;
const TRAY_MENU_SHOW_GRACE_MS: u64 = 150;
const TRAY_BLUR_DEBOUNCE_MS: u64 = 80;
const TRAY_HIDE_WAIT_TIMEOUT_MS: u64 = 500;

static TRAY_WINDOW_BUILD_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

fn tray_window_build_lock() -> &'static Mutex<()> {
    TRAY_WINDOW_BUILD_LOCK.get_or_init(|| Mutex::new(()))
}

#[derive(Clone, Default)]
pub struct TrayMenuState {
    last_shown_at: Arc<Mutex<Option<Instant>>>,
    blur_gen: Arc<Mutex<u64>>,
    menu_session_gen: Arc<AtomicU64>,
    preview_gen: Arc<AtomicU64>,
    latest_preview: Arc<Mutex<Option<TrayNoteSummary>>>,
}

impl TrayMenuState {
    pub fn new() -> Self {
        Self::default()
    }

    fn mark_shown(&self) {
        if let Ok(mut guard) = self.last_shown_at.lock() {
            *guard = Some(Instant::now());
        }
        if let Ok(mut gen) = self.blur_gen.lock() {
            *gen = gen.wrapping_add(1);
        }
        self.bump_session_gen();
    }

    fn current_session_gen(&self) -> u64 {
        self.menu_session_gen.load(Ordering::Acquire)
    }

    fn bump_session_gen(&self) -> u64 {
        self.preview_gen.fetch_add(1, Ordering::AcqRel);
        self.menu_session_gen
            .fetch_add(1, Ordering::AcqRel)
            .wrapping_add(1)
    }

    fn is_session_current(&self, expected: u64) -> bool {
        self.menu_session_gen.load(Ordering::Acquire) == expected
    }

    fn next_preview_gen(&self) -> u64 {
        self.preview_gen
            .fetch_add(1, Ordering::AcqRel)
            .wrapping_add(1)
    }

    fn is_preview_current(&self, expected: u64) -> bool {
        self.preview_gen.load(Ordering::Acquire) == expected
    }

    fn set_latest_preview_if_current(
        &self,
        expected_session: u64,
        expected_preview: u64,
        summary: TrayNoteSummary,
    ) -> bool {
        if !self.is_session_current(expected_session)
            || !self.is_preview_current(expected_preview)
        {
            return false;
        }
        if let Ok(mut guard) = self.latest_preview.lock() {
            if !self.is_session_current(expected_session)
                || !self.is_preview_current(expected_preview)
            {
                return false;
            }
            *guard = Some(summary);
            true
        } else {
            false
        }
    }

    fn clear_latest_preview(&self) {
        if let Ok(mut guard) = self.latest_preview.lock() {
            *guard = None;
        }
    }

    pub fn latest_preview(&self) -> Option<TrayNoteSummary> {
        self.latest_preview
            .lock()
            .ok()
            .and_then(|guard| guard.clone())
    }

    fn next_blur_gen(&self) -> u64 {
        if let Ok(mut gen) = self.blur_gen.lock() {
            *gen = gen.wrapping_add(1);
            *gen
        } else {
            0
        }
    }

    fn is_blur_gen_current(&self, expected: u64) -> bool {
        self.blur_gen
            .lock()
            .map(|gen| *gen == expected)
            .unwrap_or(true)
    }

    fn remaining_blur_grace(&self) -> Option<Duration> {
        let shown_at = self.last_shown_at.lock().ok().and_then(|guard| *guard)?;
        let grace = Duration::from_millis(TRAY_MENU_SHOW_GRACE_MS);
        grace.checked_sub(shown_at.elapsed())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum TrayNoteStatus {
    Desktop,
    Docked,
    Hidden,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrayNoteSummary {
    pub id: String,
    pub title: String,
    pub color: NoteColor,
    pub status: TrayNoteStatus,
    pub preview: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HiddenNoteSummary {
    pub id: String,
    pub title: String,
    pub color: NoteColor,
    pub preview: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TraySnapshot {
    pub shortcuts: ShortcutConfig,
    pub visible_count: usize,
    pub hidden_count: usize,
    pub has_update: bool,
    pub update_ready: bool,
    pub notes: Vec<TrayNoteSummary>,
    pub hidden_notes: Vec<HiddenNoteSummary>,
}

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

pub fn build_tray_snapshot(app: &AppHandle) -> TraySnapshot {
    let raw_notes = app
        .try_state::<AppState>()
        .and_then(|state| {
            state.store.lock().ok().and_then(|store| {
                let notes = store.list_notes().ok()?;
                let unreadable_ids = store.unreadable_note_ids();
                Some(
                    notes
                        .into_iter()
                        .filter(|note| !unreadable_ids.contains(&note.meta.id))
                        .collect::<Vec<_>>(),
                )
            })
        })
        .unwrap_or_default();
    let shortcuts = app
        .try_state::<SettingsManager>()
        .map(|manager| manager.shortcuts())
        .unwrap_or_default();
    let (has_update, update_ready) = app
        .try_state::<UpdaterManager>()
        .map(|manager| (manager.has_available_update(app), manager.has_ready_update()))
        .unwrap_or((false, false));
    let visible_count = raw_notes.iter().filter(|note| note.meta.visible).count();
    let hidden_count = raw_notes.len().saturating_sub(visible_count);

    let notes = raw_notes
        .iter()
        .map(|note| TrayNoteSummary {
            id: note.meta.id.clone(),
            title: note.meta.title.clone(),
            color: note.meta.color,
            status: resolve_tray_note_status(note.meta.visible, note.meta.dock_edge.is_some()),
            preview: build_preview(&note.content),
            updated_at: note.meta.updated_at.to_rfc3339(),
        })
        .collect();

    let hidden_notes = raw_notes
        .iter()
        .filter(|note| !note.meta.visible)
        .map(|note| HiddenNoteSummary {
            id: note.meta.id.clone(),
            title: note.meta.title.clone(),
            color: note.meta.color,
            preview: build_preview(&note.content),
            updated_at: note.meta.updated_at.to_rfc3339(),
        })
        .collect();

    TraySnapshot {
        shortcuts,
        visible_count,
        hidden_count,
        has_update,
        update_ready,
        notes,
        hidden_notes,
    }
}

pub fn emit_tray_refresh(app: &AppHandle) {
    if app.try_state::<AppState>().is_none() {
        return;
    }
    let snapshot = build_tray_snapshot(app);
    // Avoid resizing while the tray menu is already visible so hovering rows never jitters.
    if let Some(window) = app.get_webview_window(TRAY_MENU_LABEL) {
        if !window.is_visible().unwrap_or(false) {
            let pad = platform::popup_shadow_pad_logical();
            let height = compute_tray_menu_height(snapshot.notes.len());
            let _ = window.set_size(LogicalSize::new(
                TRAY_MENU_WIDTH + 2.0 * pad,
                height + 2.0 * pad,
            ));
        }
    }
    let _ = app.emit(TRAY_REFRESH_EVENT, &snapshot);
}

pub fn hide_tray_preview(app: &AppHandle) {
    if let Some(state) = app.try_state::<TrayMenuState>() {
        state.next_preview_gen();
        state.clear_latest_preview();
    }
    let app_handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        if let Some(window) = app_handle.get_webview_window(TRAY_PREVIEW_LABEL) {
            platform::hide_window(&window);
        }
    });
}

pub fn hide_tray_menu(app: &AppHandle) {
    if let Some(state) = app.try_state::<TrayMenuState>() {
        state.bump_session_gen();
        state.clear_latest_preview();
    }
    let app_handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        if let Some(preview) = app_handle.get_webview_window(TRAY_PREVIEW_LABEL) {
            platform::hide_window(&preview);
        }
        if let Some(menu) = app_handle.get_webview_window(TRAY_MENU_LABEL) {
            platform::hide_window(&menu);
        }
    });
}

/// Hides the tray menu and preview on the Win32/UI main thread and waits (with a bounded timeout)
/// for the hide to complete before a caller starts building a new WebView2 window.
pub async fn hide_tray_menu_and_wait(app: &AppHandle) {
    if let Some(state) = app.try_state::<TrayMenuState>() {
        state.bump_session_gen();
        state.clear_latest_preview();
    }
    let (tx, rx) = tokio::sync::oneshot::channel::<()>();
    let app_handle = app.clone();
    if app
        .run_on_main_thread(move || {
            if let Some(preview) = app_handle.get_webview_window(TRAY_PREVIEW_LABEL) {
                platform::hide_window(&preview);
            }
            if let Some(menu) = app_handle.get_webview_window(TRAY_MENU_LABEL) {
                platform::hide_window(&menu);
            }
            let _ = tx.send(());
        })
        .is_ok()
    {
        let _ = tokio::time::timeout(Duration::from_millis(TRAY_HIDE_WAIT_TIMEOUT_MS), rx).await;
    }
}

pub fn handle_tray_menu_blur(app: &AppHandle) {
    let blur_gen = app
        .try_state::<TrayMenuState>()
        .map(|state| state.next_blur_gen())
        .unwrap_or(0);
    let app_handle = app.clone();
    std::thread::spawn(move || {
        let menu_visible_now = app_handle
            .get_webview_window(TRAY_MENU_LABEL)
            .and_then(|w| w.is_visible().ok())
            .unwrap_or(false);
        if !menu_visible_now {
            hide_tray_preview(&app_handle);
            return;
        }
        std::thread::sleep(Duration::from_millis(TRAY_BLUR_DEBOUNCE_MS));
        let menu_visible = app_handle
            .get_webview_window(TRAY_MENU_LABEL)
            .and_then(|w| w.is_visible().ok())
            .unwrap_or(false);
        if !menu_visible {
            hide_tray_preview(&app_handle);
            return;
        }
        if let Some(state) = app_handle.try_state::<TrayMenuState>() {
            if !state.is_blur_gen_current(blur_gen) {
                return;
            }
            if let Some(remaining) = state.remaining_blur_grace() {
                std::thread::sleep(remaining + Duration::from_millis(20));
                if !state.is_blur_gen_current(blur_gen) {
                    return;
                }
                let still_visible = app_handle
                    .get_webview_window(TRAY_MENU_LABEL)
                    .and_then(|w| w.is_visible().ok())
                    .unwrap_or(false);
                if !still_visible {
                    hide_tray_preview(&app_handle);
                    return;
                }
            }
        }
        let menu_focused = app_handle
            .get_webview_window(TRAY_MENU_LABEL)
            .and_then(|w| w.is_focused().ok())
            .unwrap_or(false);
        let preview_focused = app_handle
            .get_webview_window(TRAY_PREVIEW_LABEL)
            .and_then(|w| w.is_focused().ok())
            .unwrap_or(false);
        if !menu_focused && !preview_focused {
            hide_tray_menu(&app_handle);
        }
    });
}

fn is_app_exiting(app: &AppHandle) -> bool {
    app.try_state::<crate::sync::SyncManager>()
        .is_some_and(|sync| sync.is_exiting())
}

pub fn ensure_tray_menu_window(app: &AppHandle) -> Result<(), String> {
    if is_app_exiting(app) || app.get_webview_window(TRAY_MENU_LABEL).is_some() {
        return Ok(());
    }
    let _build_guard = tray_window_build_lock()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if is_app_exiting(app) || app.get_webview_window(TRAY_MENU_LABEL).is_some() {
        return Ok(());
    }
    let win10_frame = platform::uses_css_rounded_frame();
    let pad = if win10_frame {
        platform::WIN10_POPUP_SHADOW_PAD
    } else {
        0.0
    };
    let url = if win10_frame {
        "index.html?view=tray&frame=win10"
    } else {
        "index.html?view=tray"
    };
    let mut builder = webview_window_builder(app, TRAY_MENU_LABEL, WebviewUrl::App(url.into()))
        .title("DayNote")
        .inner_size(TRAY_MENU_WIDTH + 2.0 * pad, TRAY_MENU_BASE_HEIGHT + 2.0 * pad)
        .decorations(false)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .visible(false);
    builder = if win10_frame {
        builder
            .transparent(true)
            .shadow(false)
            .background_color(Color(0, 0, 0, 0))
    } else {
        builder
            .shadow(true)
            .background_color(Color(0xFC, 0xF6, 0xCE, 0xFF))
    };
    let window = builder.build().map_err(|error| error.to_string())?;

    platform::apply_tool_window_style(&window);
    if !win10_frame {
        platform::apply_rounded_window_corners(&window);
    }

    let blur_app = app.clone();
    window.on_window_event(move |event| {
        if let WindowEvent::Focused(false) = event {
            let menu_visible = blur_app
                .get_webview_window(TRAY_MENU_LABEL)
                .and_then(|w| w.is_visible().ok())
                .unwrap_or(false);
            if !menu_visible {
                hide_tray_preview(&blur_app);
            } else {
                handle_tray_menu_blur(&blur_app);
            }
        }
    });
    Ok(())
}

pub fn ensure_tray_preview_window(app: &AppHandle) -> Result<(), String> {
    if is_app_exiting(app) || app.get_webview_window(TRAY_PREVIEW_LABEL).is_some() {
        return Ok(());
    }
    let _build_guard = tray_window_build_lock()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if is_app_exiting(app) || app.get_webview_window(TRAY_PREVIEW_LABEL).is_some() {
        return Ok(());
    }
    let win10_frame = platform::uses_css_rounded_frame();
    let pad = if win10_frame {
        platform::WIN10_POPUP_SHADOW_PAD
    } else {
        0.0
    };
    let url = if win10_frame {
        "index.html?view=tray-preview&frame=win10"
    } else {
        "index.html?view=tray-preview"
    };
    let mut builder =
        webview_window_builder(app, TRAY_PREVIEW_LABEL, WebviewUrl::App(url.into()))
            .title("DayNote Preview")
            .inner_size(
                TRAY_PREVIEW_WIDTH + 2.0 * pad,
                TRAY_PREVIEW_HEIGHT + 2.0 * pad,
            )
            .decorations(false)
            .resizable(false)
            .maximizable(false)
            .minimizable(false)
            .always_on_top(true)
            .skip_taskbar(true)
            .visible(false)
            .focused(false);
    builder = if win10_frame {
        builder
            .transparent(true)
            .shadow(false)
            .background_color(Color(0, 0, 0, 0))
    } else {
        builder
            .shadow(true)
            .background_color(Color(0xFC, 0xF6, 0xCE, 0xFF))
    };
    let window = builder.build().map_err(|error| error.to_string())?;

    platform::apply_tool_window_style(&window);
    if !win10_frame {
        platform::apply_rounded_window_corners(&window);
    }

    let event_app = app.clone();
    let close_win = window.clone();
    window.on_window_event(move |event| match event {
        WindowEvent::Focused(false) => {
            handle_tray_menu_blur(&event_app);
        }
        WindowEvent::CloseRequested { api, .. } => {
            if !is_app_exiting(&event_app) {
                api.prevent_close();
                platform::hide_window(&close_win);
            }
        }
        _ => {}
    });
    Ok(())
}

/// Pre-creates the hidden `tray-menu` and `tray-preview` windows synchronously on a blocking
/// worker thread so startup can sequence them after visible sticky notes without hammering the
/// Win32 main thread with concurrent WebView2 builds.
pub fn prewarm_tray_menu_blocking(app: &AppHandle) {
    let _ = ensure_tray_menu_window(app);
    let _ = ensure_tray_preview_window(app);
}

pub fn show_tray_preview_blocking(
    app: &AppHandle,
    note_id: &str,
    anchor_offset_y: f64,
) -> Result<(), String> {
    let Some(tray_win) = app.get_webview_window(TRAY_MENU_LABEL) else {
        return Ok(());
    };
    if !tray_win.is_visible().unwrap_or(false) {
        return Ok(());
    }
    let (session_gen, preview_gen) = app
        .try_state::<TrayMenuState>()
        .map(|state| (state.current_session_gen(), state.next_preview_gen()))
        .unwrap_or((0, 0));

    let Some((tray_rect, work_rect, scale)) = read_window_and_work_area(&tray_win) else {
        return Ok(());
    };

    let note = {
        let state = app.state::<AppState>();
        let store = state.store.lock().map_err(|e| e.to_string())?;
        store.get_note(note_id).ok()
    };
    let Some(note) = note else {
        hide_tray_preview(app);
        return Ok(());
    };

    let summary = TrayNoteSummary {
        id: note.meta.id.clone(),
        title: note.meta.title.clone(),
        color: note.meta.color,
        status: resolve_tray_note_status(note.meta.visible, note.meta.dock_edge.is_some()),
        preview: build_preview(&note.content),
        updated_at: note.meta.updated_at.to_rfc3339(),
    };

    ensure_tray_preview_window(app)?;
    if app.get_webview_window(TRAY_PREVIEW_LABEL).is_none() {
        return Ok(());
    }
    let is_still_current = |handle: &AppHandle| -> bool {
        let tray_visible = handle
            .get_webview_window(TRAY_MENU_LABEL)
            .and_then(|w| w.is_visible().ok())
            .unwrap_or(false);
        let gen_current = handle
            .try_state::<TrayMenuState>()
            .map(|state| {
                state.is_session_current(session_gen) && state.is_preview_current(preview_gen)
            })
            .unwrap_or(true);
        tray_visible && gen_current
    };
    if !is_still_current(app) {
        return Ok(());
    }

    if let Some(state) = app.try_state::<TrayMenuState>() {
        if !state.set_latest_preview_if_current(session_gen, preview_gen, summary.clone()) {
            return Ok(());
        }
    }

    let pad = platform::popup_shadow_pad_logical();
    let preview_w = TRAY_PREVIEW_WIDTH + 2.0 * pad;
    let preview_h = TRAY_PREVIEW_HEIGHT + 2.0 * pad;
    let (px, py) = compute_tray_preview_position_with_pad(
        tray_rect,
        work_rect,
        anchor_offset_y,
        preview_w,
        preview_h,
        scale,
        pad,
    );

    // Final visibility & session-generation check + show run on the UI main thread so an
    // in-flight worker preview call can never reveal `tray-preview` after `hide_tray_menu`.
    let app_handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        let Some(preview_win) = app_handle.get_webview_window(TRAY_PREVIEW_LABEL) else {
            return;
        };
        let tray_visible = app_handle
            .get_webview_window(TRAY_MENU_LABEL)
            .and_then(|w| w.is_visible().ok())
            .unwrap_or(false);
        let gen_current = app_handle
            .try_state::<TrayMenuState>()
            .map(|state| {
                state.is_session_current(session_gen) && state.is_preview_current(preview_gen)
            })
            .unwrap_or(true);
        if !tray_visible || !gen_current {
            platform::hide_window(&preview_win);
            return;
        }
        let _ = preview_win.set_size(LogicalSize::new(preview_w, preview_h));
        let _ = preview_win.set_position(PhysicalPosition::new(px, py));
        let _ = app_handle.emit_to(TRAY_PREVIEW_LABEL, TRAY_PREVIEW_EVENT, &summary);
        platform::show_topmost_window_no_activate_on_main_thread(&preview_win);
    });
    Ok(())
}

const TRAY_ICON_ID: &str = "daynote-tray";

pub fn refresh_tray_tooltip(app: &AppHandle) {
    if let Some(tray) = app.tray_by_id(TRAY_ICON_ID) {
        let tooltip = crate::i18n::tray_tooltip(crate::i18n::current_language());
        let _ = tray.set_tooltip(Some(tooltip));
    }
}

pub fn remove_tray_icon(app: &AppHandle) {
    let _ = app.remove_tray_by_id(TRAY_ICON_ID);
}

pub fn setup_tray(app: &AppHandle) -> tauri::Result<()> {
    let tooltip = crate::i18n::tray_tooltip(crate::i18n::current_language());
    TrayIconBuilder::with_id(TRAY_ICON_ID)
        .icon(tauri::include_image!("icons/32x32.png"))
        .tooltip(tooltip)
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button,
                button_state: MouseButtonState::Up,
                position,
                rect,
                ..
            } = event
            {
                let app = tray.app_handle();
                match button {
                    MouseButton::Left => {
                        hide_tray_menu(app);
                        show_all_notes(app);
                    }
                    MouseButton::Right => {
                        toggle_tray_menu(app, position, rect);
                    }
                    _ => {}
                }
            }
        })
        .build(app)?;
    Ok(())
}

pub fn toggle_tray_menu(app: &AppHandle, position: PhysicalPosition<f64>, rect: Rect) {
    if let Some(window) = app.get_webview_window(TRAY_MENU_LABEL) {
        if window.is_visible().unwrap_or(false) {
            hide_tray_menu(app);
            return;
        }
    }
    hide_tray_preview(app);
    let app_handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        show_tray_menu_blocking(&app_handle, position, rect);
    });
}

fn show_tray_menu_blocking(app: &AppHandle, position: PhysicalPosition<f64>, rect: Rect) {
    crate::note_popup::hide_note_popup(app);
    let session_gen = app
        .try_state::<TrayMenuState>()
        .map(|state| state.bump_session_gen())
        .unwrap_or(0);
    hide_tray_preview(app);
    let snapshot = build_tray_snapshot(app);
    let height = compute_tray_menu_height(snapshot.notes.len());

    let monitor = app
        .monitor_from_point(position.x, position.y)
        .ok()
        .flatten()
        .or_else(|| app.primary_monitor().ok().flatten())
        .or_else(|| {
            app.available_monitors()
                .ok()
                .and_then(|mut monitors| {
                    if monitors.is_empty() {
                        None
                    } else {
                        Some(monitors.remove(0))
                    }
                })
        });
    let (work_rect, scale) = match monitor {
        Some(monitor) => {
            let work_area = monitor.work_area();
            (
                RectPx {
                    x: work_area.position.x,
                    y: work_area.position.y,
                    width: work_area.size.width as i32,
                    height: work_area.size.height as i32,
                },
                monitor.scale_factor(),
            )
        }
        None => (
            RectPx {
                x: 0,
                y: 0,
                width: 1920,
                height: 1040,
            },
            1.0,
        ),
    };

    let scale_for_rect = scale.max(0.5);
    let rect_position = rect.position.to_physical::<f64>(scale_for_rect);
    let rect_size = rect.size.to_physical::<f64>(scale_for_rect);
    let (tray_x, tray_y, tray_w, tray_h) = if rect_size.width > 0.0 && rect_size.height > 0.0 {
        (
            rect_position.x,
            rect_position.y,
            rect_size.width,
            rect_size.height,
        )
    } else {
        (position.x, position.y, 0.0, 0.0)
    };
    let pad = platform::popup_shadow_pad_logical();
    let max_fit_height = ((work_rect.height as f64 / scale.max(0.5)) - 16.0).max(240.0);
    let height = height.min(max_fit_height);
    let outer_width = TRAY_MENU_WIDTH + 2.0 * pad;
    let outer_height = height + 2.0 * pad;
    let (px, py) = compute_tray_menu_position_with_pad(
        tray_x,
        tray_y,
        tray_w,
        tray_h,
        work_rect,
        outer_width,
        outer_height,
        scale,
        pad,
    );

    if app.get_webview_window(TRAY_MENU_LABEL).is_none() {
        let _ = ensure_tray_menu_window(app);
    }
    if app.get_webview_window(TRAY_MENU_LABEL).is_none() {
        return;
    }

    // Perform final session check + geometry + taskbar suppression + show atomically on the main
    // UI thread so a stale show can never resurrect the popup after `hide_tray_menu` and Windows
    // never registers a taskbar tab for `tray-menu`.
    let app_handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        if is_app_exiting(&app_handle) {
            return;
        }
        let still_current = app_handle
            .try_state::<TrayMenuState>()
            .map(|state| state.is_session_current(session_gen))
            .unwrap_or(true);
        if !still_current {
            return;
        }
        let Some(window) = app_handle.get_webview_window(TRAY_MENU_LABEL) else {
            return;
        };
        let _ = window.set_size(LogicalSize::new(outer_width, outer_height));
        let _ = app_handle.emit_to(TRAY_MENU_LABEL, TRAY_REFRESH_EVENT, &snapshot);
        let _ = window.set_position(PhysicalPosition::new(px, py));
        if let Some(state) = app_handle.try_state::<TrayMenuState>() {
            state.mark_shown();
        }
        let _ = window.show();
        let _ = window.unminimize();
        platform::apply_tool_window_style(&window);
        platform::raise_window_topmost_on_main_thread(&window);
        let _ = window.set_focus();
    });
}

pub fn show_all_notes_blocking(app: &AppHandle) {
    {
        let state = app.state::<AppState>();
        let Ok(store) = state.store.lock() else {
            return;
        };
        if store.ensure_welcome_note_with_locale(crate::i18n::is_en()).is_err() {
            return;
        }
        let groups = store.list_tab_groups().unwrap_or_default();
        let mut grouped_ids: HashSet<String> = HashSet::new();
        for group in &groups {
            for id in &group.note_ids {
                grouped_ids.insert(id.clone());
            }
            if !group.visible {
                let _ = store.patch_tab_group(
                    &group.id,
                    TabGroupPatch {
                        visible: Some(true),
                        ..Default::default()
                    },
                );
            }
        }
        let notes = store.list_notes().unwrap_or_default();
        for note in notes {
            if !note.meta.visible && !grouped_ids.contains(&note.meta.id) {
                let _ = store.patch_note(
                    &note.meta.id,
                    NotePatch {
                        visible: Some(true),
                        ..Default::default()
                    },
                );
            }
        }
    }
    crate::watcher::mark_internal_write(app);
    let _ = restore_visible_windows(app);
    app.state::<DockManager>().expand_all_docked(app);
    for (label, _) in app.state::<WindowRegistry>().all_entries() {
        focus_or_defer_reveal(app, &label);
    }
    emit_tray_refresh(app);
}

pub fn show_all_notes(app: &AppHandle) {
    let app_handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || show_all_notes_blocking(&app_handle));
}

pub fn hide_all_notes_blocking(app: &AppHandle) {
    {
        let state = app.state::<AppState>();
        let Ok(store) = state.store.lock() else {
            return;
        };
        if let Ok(groups) = store.list_tab_groups() {
            for group in groups {
                let _ = store.patch_tab_group(
                    &group.id,
                    TabGroupPatch {
                        visible: Some(false),
                        ..Default::default()
                    },
                );
            }
        }
        if let Ok(notes) = store.list_notes() {
            for note in notes {
                if note.meta.visible {
                    let _ = store.patch_note(
                        &note.meta.id,
                        NotePatch {
                            visible: Some(false),
                            ..Default::default()
                        },
                    );
                }
            }
        }
    }
    crate::watcher::mark_internal_write(app);
    close_all_note_windows(app);
    emit_tray_refresh(app);
}

pub fn hide_all_notes(app: &AppHandle) {
    let app_handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || hide_all_notes_blocking(&app_handle));
}

pub fn restore_note_blocking(app: &AppHandle, id: &str) -> Result<(), String> {
    let hosting_group = {
        let state = app.state::<AppState>();
        let store = state.store.lock().map_err(|e| e.to_string())?;
        store.find_group_for_note(id).map_err(|e| e.to_string())?
    };
    if hosting_group.is_some() {
        return focus_note_blocking(app, id);
    }

    let state = app.state::<AppState>();
    let note = {
        let store = state.store.lock().map_err(|e| e.to_string())?;
        store
            .patch_note(
                id,
                NotePatch {
                    visible: Some(true),
                    ..Default::default()
                },
            )
            .map_err(|e| e.to_string())?
    };
    crate::watcher::mark_internal_write(app);
    let label = open_note_window(app, &note, false)?;
    focus_or_defer_reveal(app, &label);
    if note.meta.dock_edge.is_some() {
        app.state::<DockManager>().expand_window_if_hidden(
            app,
            &label,
            crate::telemetry::DockExpandTrigger::Tray,
        );
    }
    emit_tray_refresh(app);
    Ok(())
}

pub fn focus_note_blocking(app: &AppHandle, note_id: &str) -> Result<(), String> {
    let hosting_group = {
        let state = app.state::<AppState>();
        let store = state.store.lock().map_err(|e| e.to_string())?;
        store
            .find_group_for_note(note_id)
            .map_err(|e| e.to_string())?
    };

    if let Some(group) = hosting_group {
        let registry = app.state::<WindowRegistry>();
        let open_label = registry
            .label_for_group(&group.id)
            .filter(|label| app.get_webview_window(label).is_some());

        if let Some(label) = open_label {
            {
                let state = app.state::<AppState>();
                let store = state.store.lock().map_err(|e| e.to_string())?;
                store
                    .activate_group_tab(&group.id, note_id)
                    .map_err(|e| e.to_string())?;
                if !group.visible {
                    store
                        .patch_tab_group(
                            &group.id,
                            TabGroupPatch {
                                visible: Some(true),
                                ..Default::default()
                            },
                        )
                        .map_err(|e| e.to_string())?;
                }
            }
            crate::watcher::mark_internal_write(app);
            let _ = emit_window_tabs_changed(app, &label);
            app.state::<DockManager>().expand_window_if_hidden(
                app,
                &label,
                crate::telemetry::DockExpandTrigger::Tray,
            );
            focus_or_defer_reveal(app, &label);
            emit_tray_refresh(app);
            return Ok(());
        }

        let updated_group = {
            let state = app.state::<AppState>();
            let store = state.store.lock().map_err(|e| e.to_string())?;
            store
                .patch_tab_group(
                    &group.id,
                    TabGroupPatch {
                        visible: Some(true),
                        active_note_id: Some(note_id.to_string()),
                        ..Default::default()
                    },
                )
                .map_err(|e| e.to_string())?
        };
        crate::watcher::mark_internal_write(app);
        let label = open_group_window(app, &updated_group, false)?;
        focus_or_defer_reveal(app, &label);
        if updated_group.dock_edge.is_some() {
            app.state::<DockManager>().expand_window_if_hidden(
                app,
                &label,
                crate::telemetry::DockExpandTrigger::Tray,
            );
        }
        emit_tray_refresh(app);
        return Ok(());
    }

    let note = {
        let state = app.state::<AppState>();
        let store = state.store.lock().map_err(|e| e.to_string())?;
        store.get_note(note_id).map_err(|e| e.to_string())?
    };
    if !note.meta.visible {
        return restore_note_blocking(app, note_id);
    }

    let label = open_note_window(app, &note, false)?;
    if note.meta.dock_edge.is_some() {
        app.state::<DockManager>().expand_window_if_hidden(
            app,
            &label,
            crate::telemetry::DockExpandTrigger::Tray,
        );
    }
    focus_or_defer_reveal(app, &label);
    Ok(())
}

pub fn hide_note_from_tray_blocking(app: &AppHandle, note_id: &str) -> Result<(), String> {
    let hosting_group = {
        let state = app.state::<AppState>();
        let store = state.store.lock().map_err(|e| e.to_string())?;
        store
            .find_group_for_note(note_id)
            .map_err(|e| e.to_string())?
    };

    if let Some(group) = hosting_group {
        let outcome = {
            let state = app.state::<AppState>();
            let store = state.store.lock().map_err(|e| e.to_string())?;
            store
                .detach_note_from_group(&group.id, note_id, None, None, false)
                .map_err(|e| e.to_string())?
        };
        crate::watcher::mark_internal_write(app);

        let registry = app.state::<WindowRegistry>();
        if let Some(label) = registry.label_for_group(&group.id) {
            if let Some(remaining_group) = outcome.remaining_group {
                registry.set_group_members(&remaining_group.id, remaining_group.note_ids.clone());
                let _ = emit_window_tabs_changed(app, &label);
            } else if let Some(dissolved_note) = outcome.dissolved_note {
                registry.remove_group_members(&group.id);
                registry.set_host(&label, WindowHost::Single(dissolved_note.meta.id.clone()));
                let _ = emit_window_tabs_changed(app, &label);
            } else {
                registry.remove_group_members(&group.id);
                close_window_by_label(app, &label);
            }
        }
        hide_tray_preview(app);
        emit_tray_refresh(app);
        return Ok(());
    }

    {
        let state = app.state::<AppState>();
        let store = state.store.lock().map_err(|e| e.to_string())?;
        store
            .patch_note(
                note_id,
                NotePatch {
                    visible: Some(false),
                    ..Default::default()
                },
            )
            .map_err(|e| e.to_string())?;
    }
    crate::watcher::mark_internal_write(app);
    close_note_window(app, note_id);
    hide_tray_preview(app);
    emit_tray_refresh(app);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_keeps_first_six_non_empty_trimmed_lines() {
        let content = "\n  # Title  \n\nline two\n line three \nline four\nline five\nline six\nline seven";
        assert_eq!(
            build_preview(content),
            "# Title\nline two\nline three\nline four\nline five\nline six"
        );
        assert_eq!(build_preview("   \n\n"), "");
    }

    #[test]
    fn status_precedence_prefers_hidden_then_docked_then_desktop() {
        assert_eq!(resolve_tray_note_status(false, true), TrayNoteStatus::Hidden);
        assert_eq!(resolve_tray_note_status(false, false), TrayNoteStatus::Hidden);
        assert_eq!(resolve_tray_note_status(true, true), TrayNoteStatus::Docked);
        assert_eq!(resolve_tray_note_status(true, false), TrayNoteStatus::Desktop);
    }

    #[test]
    fn tray_menu_height_scales_with_total_notes_and_caps_at_max() {
        assert_eq!(compute_tray_menu_height(0), TRAY_MENU_BASE_HEIGHT);
        let one = compute_tray_menu_height(1);
        let three = compute_tray_menu_height(3);
        assert!(one > TRAY_MENU_BASE_HEIGHT);
        assert!(three > one);
        assert_eq!(compute_tray_menu_height(7), TRAY_MENU_MAX_HEIGHT);
        assert_eq!(compute_tray_menu_height(20), TRAY_MENU_MAX_HEIGHT);
    }

    #[test]
    fn tray_preview_prefers_left_side_and_flips_right_when_cramped() {
        let work = RectPx {
            x: 0,
            y: 0,
            width: 1920,
            height: 1040,
        };
        let tray_right = RectPx {
            x: 1600,
            y: 520,
            width: 308,
            height: 510,
        };
        let (lx, ly) = compute_tray_preview_position(
            tray_right,
            work,
            100.0,
            TRAY_PREVIEW_WIDTH,
            TRAY_PREVIEW_HEIGHT,
            1.0,
        );
        assert_eq!(lx, 1600 - 8 - TRAY_PREVIEW_WIDTH as i32);
        assert_eq!(ly, 520 + 100 - 16);

        let tray_left = RectPx {
            x: 12,
            y: 520,
            width: 308,
            height: 510,
        };
        let (rx, ry) = compute_tray_preview_position(
            tray_left,
            work,
            450.0,
            TRAY_PREVIEW_WIDTH,
            TRAY_PREVIEW_HEIGHT,
            1.0,
        );
        assert_eq!(rx, 12 + 308 + 8);
        assert!(ry + TRAY_PREVIEW_HEIGHT as i32 <= work.bottom() - 4);
    }

    #[test]
    fn tray_menu_position_sits_above_bottom_taskbar_and_stays_in_work_area() {
        let work = RectPx {
            x: 0,
            y: 0,
            width: 1920,
            height: 1040,
        };
        let (x, y) = compute_tray_menu_position(
            1800.0,
            1044.0,
            32.0,
            28.0,
            work,
            TRAY_MENU_WIDTH,
            TRAY_MENU_BASE_HEIGHT,
            1.0,
        );
        assert!(x >= work.x);
        assert!(x + TRAY_MENU_WIDTH as i32 <= work.right());
        assert!(y >= work.y);
        assert!(y + TRAY_MENU_BASE_HEIGHT as i32 <= work.bottom());
        assert_eq!(y, 1040 - TRAY_MENU_BASE_HEIGHT as i32 - 4);
    }

    #[test]
    fn tray_menu_position_clamps_for_top_taskbar_and_scaled_displays() {
        let work = RectPx {
            x: 0,
            y: 40,
            width: 1920,
            height: 1000,
        };
        let (x, y) = compute_tray_menu_position(
            1800.0,
            8.0,
            24.0,
            24.0,
            work,
            TRAY_MENU_WIDTH,
            TRAY_MENU_MAX_HEIGHT,
            1.5,
        );
        let width_px = (TRAY_MENU_WIDTH * 1.5) as i32;
        let height_px = (TRAY_MENU_MAX_HEIGHT * 1.5) as i32;
        assert!(x >= work.x);
        assert!(x + width_px <= work.right());
        assert!(y >= work.y);
        assert!(y + height_px <= work.bottom());
    }

    #[test]
    fn tray_snapshot_serializes_camel_case_fields() {
        let snapshot = TraySnapshot {
            shortcuts: ShortcutConfig::default(),
            visible_count: 2,
            hidden_count: 1,
            has_update: true,
            update_ready: true,
            notes: vec![
                TrayNoteSummary {
                    id: "note-2".to_string(),
                    title: "桌面便签".to_string(),
                    color: NoteColor::Mint,
                    status: TrayNoteStatus::Docked,
                    preview: "docked".to_string(),
                    updated_at: "2026-01-02T00:00:00+00:00".to_string(),
                },
                TrayNoteSummary {
                    id: "note-1".to_string(),
                    title: "隐藏便签".to_string(),
                    color: NoteColor::Yellow,
                    status: TrayNoteStatus::Hidden,
                    preview: "hello".to_string(),
                    updated_at: "2026-01-01T00:00:00+00:00".to_string(),
                },
            ],
            hidden_notes: vec![HiddenNoteSummary {
                id: "note-1".to_string(),
                title: "隐藏便签".to_string(),
                color: NoteColor::Yellow,
                preview: "hello".to_string(),
                updated_at: "2026-01-01T00:00:00+00:00".to_string(),
            }],
        };
        let value = serde_json::to_value(&snapshot).expect("serialize tray snapshot");
        assert_eq!(value["visibleCount"], 2);
        assert_eq!(value["hiddenCount"], 1);
        assert_eq!(value["hasUpdate"], true);
        assert_eq!(value["updateReady"], true);
        assert_eq!(value["shortcuts"]["newNote"], "CommandOrControl+Alt+N");
        assert_eq!(value["notes"][0]["status"], "docked");
        assert_eq!(value["notes"][1]["status"], "hidden");
        assert_eq!(value["hiddenNotes"][0]["id"], "note-1");
        assert_eq!(value["hiddenNotes"][0]["color"], "yellow");
        assert_eq!(value["hiddenNotes"][0]["updatedAt"], "2026-01-01T00:00:00+00:00");
    }

    #[test]
    fn tray_menu_state_session_and_preview_generations_invalidate_stale_previews() {
        let state = TrayMenuState::new();
        let initial_session = state.current_session_gen();
        let preview_a = state.next_preview_gen();
        assert!(state.is_session_current(initial_session));
        assert!(state.is_preview_current(preview_a));

        // Newer preview invalidates previous preview without ending menu session.
        let preview_b = state.next_preview_gen();
        assert!(state.is_session_current(initial_session));
        assert!(!state.is_preview_current(preview_a));
        assert!(state.is_preview_current(preview_b));

        // Hiding or re-showing menu bumps session generation and invalidates in-flight previews.
        let next_session = state.bump_session_gen();
        assert_ne!(next_session, initial_session);
        assert!(!state.is_session_current(initial_session));
        assert!(state.is_session_current(next_session));
        assert!(!state.is_preview_current(preview_b));
    }

    #[test]
    fn tray_menu_state_latest_preview_respects_generations_and_clears_on_hide() {
        let state = TrayMenuState::new();
        assert!(state.latest_preview().is_none());

        let session = state.current_session_gen();
        let gen_a = state.next_preview_gen();
        let summary_a = TrayNoteSummary {
            id: "note-a".to_string(),
            title: "Note A".to_string(),
            color: NoteColor::Yellow,
            status: TrayNoteStatus::Desktop,
            preview: "alpha".to_string(),
            updated_at: "2027-01-01T00:00:00Z".to_string(),
        };
        assert!(state.set_latest_preview_if_current(session, gen_a, summary_a.clone()));
        assert_eq!(state.latest_preview().map(|s| s.id), Some("note-a".to_string()));

        // A newer preview generation rejects late writes from an earlier preview generation.
        let gen_b = state.next_preview_gen();
        assert!(!state.set_latest_preview_if_current(session, gen_a, summary_a));
        let summary_b = TrayNoteSummary {
            id: "note-b".to_string(),
            title: "Note B".to_string(),
            color: NoteColor::Mint,
            status: TrayNoteStatus::Docked,
            preview: "beta".to_string(),
            updated_at: "2027-01-02T00:00:00Z".to_string(),
        };
        assert!(state.set_latest_preview_if_current(session, gen_b, summary_b.clone()));
        assert_eq!(state.latest_preview().map(|s| s.id), Some("note-b".to_string()));

        // Clearing + bumping session prevents stale updates from re-populating latest_preview.
        state.bump_session_gen();
        state.clear_latest_preview();
        assert!(state.latest_preview().is_none());
        assert!(!state.set_latest_preview_if_current(session, gen_b, summary_b));
        assert!(state.latest_preview().is_none());
    }

    #[test]
    fn tray_positions_with_win10_shadow_pad_keep_visual_card_edges_identical() {
        let work = RectPx {
            x: 0,
            y: 0,
            width: 1920,
            height: 1040,
        };
        let pad = platform::WIN10_POPUP_SHADOW_PAD;
        let pad_px = pad as i32;

        // Tray menu: visual card position with pad=8 matches pad=0 exactly.
        let (x0, y0) = compute_tray_menu_position_with_pad(
            1800.0,
            1044.0,
            32.0,
            28.0,
            work,
            TRAY_MENU_WIDTH,
            TRAY_MENU_BASE_HEIGHT,
            1.0,
            0.0,
        );
        let (x_pad, y_pad) = compute_tray_menu_position_with_pad(
            1800.0,
            1044.0,
            32.0,
            28.0,
            work,
            TRAY_MENU_WIDTH + 2.0 * pad,
            TRAY_MENU_BASE_HEIGHT + 2.0 * pad,
            1.0,
            pad,
        );
        assert_eq!(x_pad + pad_px, x0);
        assert_eq!(y_pad + pad_px, y0);

        // Tray preview: visual card gap (8px) and vertical alignment match pad=0 exactly.
        let tray_card = RectPx {
            x: 1600,
            y: 520,
            width: TRAY_MENU_WIDTH as i32,
            height: 510,
        };
        let tray_outer = RectPx {
            x: tray_card.x - pad_px,
            y: tray_card.y - pad_px,
            width: tray_card.width + 2 * pad_px,
            height: tray_card.height + 2 * pad_px,
        };
        let (px0, py0) = compute_tray_preview_position_with_pad(
            tray_card,
            work,
            100.0,
            TRAY_PREVIEW_WIDTH,
            TRAY_PREVIEW_HEIGHT,
            1.0,
            0.0,
        );
        let (px_pad, py_pad) = compute_tray_preview_position_with_pad(
            tray_outer,
            work,
            100.0 + pad,
            TRAY_PREVIEW_WIDTH + 2.0 * pad,
            TRAY_PREVIEW_HEIGHT + 2.0 * pad,
            1.0,
            pad,
        );
        assert_eq!(px_pad + pad_px, px0);
        assert_eq!(py_pad + pad_px, py0);

        // Right-side flip also maintains exact 8px visual gap between cards.
        let tray_left_card = RectPx {
            x: 12,
            y: 520,
            width: TRAY_MENU_WIDTH as i32,
            height: 510,
        };
        let tray_left_outer = RectPx {
            x: tray_left_card.x - pad_px,
            y: tray_left_card.y - pad_px,
            width: tray_left_card.width + 2 * pad_px,
            height: tray_left_card.height + 2 * pad_px,
        };
        let (rx0, _) = compute_tray_preview_position_with_pad(
            tray_left_card,
            work,
            100.0,
            TRAY_PREVIEW_WIDTH,
            TRAY_PREVIEW_HEIGHT,
            1.0,
            0.0,
        );
        let (rx_pad, _) = compute_tray_preview_position_with_pad(
            tray_left_outer,
            work,
            100.0 + pad,
            TRAY_PREVIEW_WIDTH + 2.0 * pad,
            TRAY_PREVIEW_HEIGHT + 2.0 * pad,
            1.0,
            pad,
        );
        assert_eq!(rx_pad + pad_px, rx0);
    }
}
