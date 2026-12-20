use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use daynote_core::{NoteColor, NotePatch};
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
    close_all_note_windows, close_note_window, open_note_window, reveal_window_once,
    webview_window_builder, window_label_for_note,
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

#[derive(Clone, Default)]
pub struct TrayMenuState {
    last_shown_at: Arc<Mutex<Option<Instant>>>,
    blur_gen: Arc<Mutex<u64>>,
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

    fn can_hide_on_blur(&self) -> bool {
        self.last_shown_at
            .lock()
            .ok()
            .and_then(|guard| *guard)
            .map(|shown_at| shown_at.elapsed() >= Duration::from_millis(TRAY_MENU_SHOW_GRACE_MS))
            .unwrap_or(true)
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

/// Computes the physical top-left position for the side preview window next to `tray-menu`.
/// Prefers placing the preview 8 logical pixels to the left of `tray-menu`, flipping to the
/// right side when space on the left is insufficient, while staying clamped within `work_area`.
pub fn compute_tray_preview_position(
    tray_rect: RectPx,
    work_area: RectPx,
    anchor_offset_y_logical: f64,
    preview_width_logical: f64,
    preview_height_logical: f64,
    scale: f64,
) -> (i32, i32) {
    let scale = if scale.is_finite() && scale > 0.1 {
        scale
    } else {
        1.0
    };
    let preview_w = preview_width_logical * scale;
    let preview_h = preview_height_logical * scale;
    let gap = TRAY_PREVIEW_GAP_LOGICAL * scale;
    let edge_margin = 4.0 * scale;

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
    let raw_y = tray_rect.y as f64 + safe_offset * scale - 16.0 * scale;
    let min_y = work_top + edge_margin;
    let max_y = (work_bottom - preview_h - edge_margin).max(min_y);
    let y = raw_y.clamp(min_y, max_y);

    (x.round() as i32, y.round() as i32)
}

/// Computes the physical top-left position for the tray popup so it appears next to the tray
/// icon (above the taskbar by default) while staying fully inside the monitor work area.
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
    let scale = if scale.is_finite() && scale > 0.1 {
        scale
    } else {
        1.0
    };
    let window_w = window_width_logical * scale;
    let window_h = window_height_logical * scale;
    let work_left = work_area.x as f64;
    let work_top = work_area.y as f64;
    let work_right = work_area.right() as f64;
    let work_bottom = work_area.bottom() as f64;
    let edge_margin = 4.0 * scale;
    let gap = 8.0 * scale;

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

pub fn build_tray_snapshot(app: &AppHandle) -> TraySnapshot {
    let raw_notes = app
        .state::<AppState>()
        .store
        .lock()
        .ok()
        .and_then(|store| store.list_notes().ok())
        .unwrap_or_default();
    let shortcuts = app
        .try_state::<SettingsManager>()
        .map(|manager| manager.shortcuts())
        .unwrap_or_default();
    let has_update = app
        .try_state::<UpdaterManager>()
        .map(|manager| manager.has_available_update())
        .unwrap_or(false);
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
        notes,
        hidden_notes,
    }
}

pub fn emit_tray_refresh(app: &AppHandle) {
    let snapshot = build_tray_snapshot(app);
    // Avoid resizing while the tray menu is already visible so hovering rows never jitters.
    if let Some(window) = app.get_webview_window(TRAY_MENU_LABEL) {
        if !window.is_visible().unwrap_or(false) {
            let height = compute_tray_menu_height(snapshot.notes.len());
            let _ = window.set_size(LogicalSize::new(TRAY_MENU_WIDTH, height));
        }
    }
    let _ = app.emit(TRAY_REFRESH_EVENT, &snapshot);
}

pub fn hide_tray_preview(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(TRAY_PREVIEW_LABEL) {
        let _ = window.hide();
    }
}

pub fn hide_tray_menu(app: &AppHandle) {
    hide_tray_preview(app);
    if let Some(window) = app.get_webview_window(TRAY_MENU_LABEL) {
        let _ = window.hide();
    }
}

pub fn handle_tray_menu_blur(app: &AppHandle) {
    let blur_gen = app
        .try_state::<TrayMenuState>()
        .map(|state| state.next_blur_gen())
        .unwrap_or(0);
    let app_handle = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(TRAY_BLUR_DEBOUNCE_MS));
        let should_check = app_handle
            .try_state::<TrayMenuState>()
            .map(|state| state.is_blur_gen_current(blur_gen) && state.can_hide_on_blur())
            .unwrap_or(true);
        if !should_check {
            return;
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

pub fn ensure_tray_menu_window(app: &AppHandle) -> Result<(), String> {
    if app.get_webview_window(TRAY_MENU_LABEL).is_some() {
        return Ok(());
    }
    let window = webview_window_builder(
        app,
        TRAY_MENU_LABEL,
        WebviewUrl::App("index.html?view=tray".into()),
    )
    .title("DayNote")
    .inner_size(TRAY_MENU_WIDTH, TRAY_MENU_BASE_HEIGHT)
    .decorations(false)
    .resizable(false)
    .maximizable(false)
    .minimizable(false)
    .always_on_top(true)
    .skip_taskbar(true)
    .shadow(true)
    .visible(false)
    .background_color(Color(0xFC, 0xF6, 0xCE, 0xFF))
    .build()
    .map_err(|error| error.to_string())?;

    let blur_app = app.clone();
    window.on_window_event(move |event| {
        if let WindowEvent::Focused(false) = event {
            handle_tray_menu_blur(&blur_app);
        }
    });
    Ok(())
}

pub fn ensure_tray_preview_window(app: &AppHandle) -> Result<(), String> {
    if app.get_webview_window(TRAY_PREVIEW_LABEL).is_some() {
        return Ok(());
    }
    let window = webview_window_builder(
        app,
        TRAY_PREVIEW_LABEL,
        WebviewUrl::App("index.html?view=tray-preview".into()),
    )
    .title("DayNote Preview")
    .inner_size(TRAY_PREVIEW_WIDTH, TRAY_PREVIEW_HEIGHT)
    .decorations(false)
    .resizable(false)
    .maximizable(false)
    .minimizable(false)
    .always_on_top(true)
    .skip_taskbar(true)
    .shadow(true)
    .visible(false)
    .focused(false)
    .background_color(Color(0xFC, 0xF6, 0xCE, 0xFF))
    .build()
    .map_err(|error| error.to_string())?;

    let blur_app = app.clone();
    window.on_window_event(move |event| {
        if let WindowEvent::Focused(false) = event {
            handle_tray_menu_blur(&blur_app);
        }
    });
    Ok(())
}

/// Pre-creates the hidden `tray-menu` and `tray-preview` windows off the main thread so
/// right-clicking the tray icon and hovering rows feel instantaneous.
pub fn prewarm_tray_menu(app: &AppHandle) {
    let app_handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _ = ensure_tray_menu_window(&app_handle);
        let _ = ensure_tray_preview_window(&app_handle);
    });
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
    let Some(preview_win) = app.get_webview_window(TRAY_PREVIEW_LABEL) else {
        return Ok(());
    };
    if !tray_win.is_visible().unwrap_or(false) {
        return Ok(());
    }

    let (px, py) = compute_tray_preview_position(
        tray_rect,
        work_rect,
        anchor_offset_y,
        TRAY_PREVIEW_WIDTH,
        TRAY_PREVIEW_HEIGHT,
        scale,
    );
    let _ = preview_win.set_size(LogicalSize::new(TRAY_PREVIEW_WIDTH, TRAY_PREVIEW_HEIGHT));
    let _ = preview_win.set_position(PhysicalPosition::new(px, py));
    let _ = app.emit_to(TRAY_PREVIEW_LABEL, TRAY_PREVIEW_EVENT, &summary);
    platform::show_window_no_activate(&preview_win);
    Ok(())
}

pub fn setup_tray(app: &AppHandle) -> tauri::Result<()> {
    let tooltip = if cfg!(debug_assertions) {
        "DayNote 便签 (开发测试)"
    } else {
        "DayNote 便签"
    };
    TrayIconBuilder::new()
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
    let app_handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        show_tray_menu_blocking(&app_handle, position, rect);
    });
}

fn show_tray_menu_blocking(app: &AppHandle, position: PhysicalPosition<f64>, rect: Rect) {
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
    let max_fit_height = ((work_rect.height as f64 / scale.max(0.5)) - 16.0).max(240.0);
    let height = height.min(max_fit_height);
    let (px, py) = compute_tray_menu_position(
        tray_x,
        tray_y,
        tray_w,
        tray_h,
        work_rect,
        TRAY_MENU_WIDTH,
        height,
        scale,
    );

    if app.get_webview_window(TRAY_MENU_LABEL).is_none() {
        let _ = ensure_tray_menu_window(app);
    }
    let Some(window) = app.get_webview_window(TRAY_MENU_LABEL) else {
        return;
    };

    let _ = window.set_size(LogicalSize::new(TRAY_MENU_WIDTH, height));
    let _ = app.emit_to(TRAY_MENU_LABEL, TRAY_REFRESH_EVENT, &snapshot);
    let _ = window.set_position(PhysicalPosition::new(px, py));
    if let Some(state) = app.try_state::<TrayMenuState>() {
        state.mark_shown();
    }
    let _ = window.show();
    let _ = window.unminimize();
    let _ = window.set_focus();
}

pub fn show_all_notes_blocking(app: &AppHandle) {
    let state = app.state::<AppState>();
    let notes = {
        let Ok(store) = state.store.lock() else {
            return;
        };
        let Ok(mut notes) = store.ensure_welcome_note() else {
            return;
        };
        for note in &mut notes {
            if !note.meta.visible {
                if let Ok(updated) = store.patch_note(
                    &note.meta.id,
                    NotePatch {
                        visible: Some(true),
                        ..Default::default()
                    },
                ) {
                    *note = updated;
                }
            }
        }
        notes
    };
    crate::watcher::mark_internal_write(app);
    for note in notes {
        if note.meta.visible {
            let _ = open_note_window(app, &note, false);
            reveal_window_once(app, &note.meta.id, true);
        }
    }
    app.state::<DockManager>().expand_all_docked(app);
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
        let Ok(notes) = store.list_notes() else {
            return;
        };
        for note in notes {
            let _ = store.patch_note(
                &note.meta.id,
                NotePatch {
                    visible: Some(false),
                    ..Default::default()
                },
            );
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
    open_note_window(app, &note, false)?;
    reveal_window_once(app, id, true);
    if note.meta.dock_edge.is_some() {
        app.state::<DockManager>().expand_note_if_hidden(app, id);
    }
    emit_tray_refresh(app);
    Ok(())
}

pub fn focus_note_blocking(app: &AppHandle, note_id: &str) -> Result<(), String> {
    let note = {
        let state = app.state::<AppState>();
        let store = state.store.lock().map_err(|e| e.to_string())?;
        store.get_note(note_id).map_err(|e| e.to_string())?
    };
    if !note.meta.visible {
        return restore_note_blocking(app, note_id);
    }

    let label = window_label_for_note(note_id);
    if app.get_webview_window(&label).is_none() {
        open_note_window(app, &note, false)?;
    }
    if note.meta.dock_edge.is_some() {
        app.state::<DockManager>().expand_note_if_hidden(app, note_id);
    }
    reveal_window_once(app, note_id, true);
    Ok(())
}

pub fn hide_note_from_tray_blocking(app: &AppHandle, note_id: &str) -> Result<(), String> {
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
    app.state::<DockManager>()
        .unregister_window_and_rebalance(app, note_id);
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
        assert_eq!(value["shortcuts"]["newNote"], "CommandOrControl+Alt+N");
        assert_eq!(value["notes"][0]["status"], "docked");
        assert_eq!(value["notes"][1]["status"], "hidden");
        assert_eq!(value["hiddenNotes"][0]["id"], "note-1");
        assert_eq!(value["hiddenNotes"][0]["color"], "yellow");
        assert_eq!(value["hiddenNotes"][0]["updatedAt"], "2026-01-01T00:00:00+00:00");
    }
}
