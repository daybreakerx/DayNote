use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use tauri::window::Color;
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, WebviewUrl};

use crate::commands::AppState;
use crate::dock::{read_window_and_work_area, DockManager};
use crate::windows::{webview_window_builder, WindowHost, WindowRegistry};

pub const CHEATSHEET_WINDOW_LABEL: &str = "cheatsheet";
pub const INSERT_MARKDOWN_EVENT: &str = "daynote://insert-markdown";
pub const CHEATSHEET_TARGET_CHANGED_EVENT: &str = "daynote://cheatsheet-target-changed";

const CHEATSHEET_WIDTH: f64 = 456.0;
const CHEATSHEET_HEIGHT: f64 = 600.0;
const CHEATSHEET_MIN_WIDTH: f64 = 400.0;
const CHEATSHEET_MIN_HEIGHT: f64 = 460.0;

#[derive(Default)]
pub struct LastFocusedNoteState {
    last_focused_window_label: Mutex<Option<String>>,
}

impl LastFocusedNoteState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_focused(&self, label: String) {
        if let Ok(mut guard) = self.last_focused_window_label.lock() {
            *guard = Some(label);
        }
    }

    pub fn clear_if_matching(&self, label: &str) {
        if let Ok(mut guard) = self.last_focused_window_label.lock() {
            if guard.as_deref() == Some(label) {
                *guard = None;
            }
        }
    }

    pub fn clear(&self) {
        if let Ok(mut guard) = self.last_focused_window_label.lock() {
            *guard = None;
        }
    }

    pub fn get(&self) -> Option<String> {
        self.last_focused_window_label
            .lock()
            .ok()
            .and_then(|guard| guard.clone())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InsertMarkdownPayload {
    pub prefix: String,
    #[serde(default)]
    pub suffix: Option<String>,
    #[serde(default)]
    pub placeholder: Option<String>,
    #[serde(default)]
    pub block: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CheatSheetTarget {
    pub window_label: String,
    pub note_id: String,
    pub title: String,
}

fn resolve_active_note_for_label(app: &AppHandle, label: &str) -> Option<(String, String)> {
    let registry = app.try_state::<WindowRegistry>()?;
    let host = registry.host_for_label(label)?;
    let state = app.try_state::<AppState>()?;
    let store = state.store.lock().ok()?;
    match host {
        WindowHost::Single(note_id) => {
            let note = store.get_note(&note_id).ok()?;
            Some((note.meta.id, note.meta.title))
        }
        WindowHost::Group(group_id) => {
            let group = store.get_tab_group(&group_id).ok()?;
            let active_id = if !group.active_note_id.is_empty() {
                group.active_note_id
            } else {
                group.note_ids.first()?.clone()
            };
            let note = store.get_note(&active_id).ok()?;
            Some((note.meta.id, note.meta.title))
        }
    }
}

fn build_target_for_label(app: &AppHandle, label: &str) -> Option<CheatSheetTarget> {
    let win = app.get_webview_window(label)?;
    let is_docked_hidden = app
        .try_state::<DockManager>()
        .is_some_and(|dock| dock.is_docked_hidden(label));
    if !win.is_visible().unwrap_or(false) && !is_docked_hidden {
        return None;
    }
    let (note_id, title) = resolve_active_note_for_label(app, label)?;
    Some(CheatSheetTarget {
        window_label: label.to_string(),
        note_id,
        title,
    })
}

/// Resolves the target note for cheatsheet insertion: prefers the last focused visible
/// sticky note window and falls back to any open visible sticky note window.
pub fn get_cheatsheet_target(app: &AppHandle) -> Option<CheatSheetTarget> {
    if let Some(label) = app
        .try_state::<LastFocusedNoteState>()
        .and_then(|state| state.get())
    {
        if let Some(target) = build_target_for_label(app, &label) {
            return Some(target);
        }
    }

    let mut labels: Vec<String> = app
        .try_state::<WindowRegistry>()
        .map(|reg| reg.all_entries().into_iter().map(|(label, _)| label).collect())
        .unwrap_or_default();
    labels.sort();

    for label in labels {
        if let Some(target) = build_target_for_label(app, &label) {
            return Some(target);
        }
    }

    None
}

fn emit_target_if_cheatsheet_open(app: &AppHandle, target: Option<CheatSheetTarget>) {
    if app.get_webview_window(CHEATSHEET_WINDOW_LABEL).is_some() {
        let _ = app.emit_to(
            CHEATSHEET_WINDOW_LABEL,
            CHEATSHEET_TARGET_CHANGED_EVENT,
            target,
        );
    }
}

/// Records the focused sticky note window and notifies an open cheatsheet window without
/// performing blocking Win32 window queries inside `on_window_event`.
pub fn on_note_window_focused(app: &AppHandle, window_label: &str) {
    if let Some(state) = app.try_state::<LastFocusedNoteState>() {
        state.set_focused(window_label.to_string());
    }
    if app.get_webview_window(CHEATSHEET_WINDOW_LABEL).is_none() {
        return;
    }
    let app_handle = app.clone();
    let label_owned = window_label.to_string();
    tauri::async_runtime::spawn_blocking(move || {
        if let Some((note_id, title)) = resolve_active_note_for_label(&app_handle, &label_owned) {
            emit_target_if_cheatsheet_open(
                &app_handle,
                Some(CheatSheetTarget {
                    window_label: label_owned,
                    note_id,
                    title,
                }),
            );
        }
    });
}

/// Refreshes the cheatsheet footer when a window's active tab or tabs change.
pub fn notify_window_target_updated(app: &AppHandle, window_label: &str) {
    if app.get_webview_window(CHEATSHEET_WINDOW_LABEL).is_none() {
        return;
    }
    let app_handle = app.clone();
    let updated_label = window_label.to_string();
    tauri::async_runtime::spawn_blocking(move || {
        if let Some(target) = get_cheatsheet_target(&app_handle) {
            if target.window_label == updated_label {
                emit_target_if_cheatsheet_open(&app_handle, Some(target));
            }
        }
    });
}

/// Clears focus tracking if the destroyed window was the last focused note and asynchronously
/// refreshes the cheatsheet target footer if the cheatsheet window is open.
pub fn on_note_window_destroyed(app: &AppHandle, window_label: &str) {
    if let Some(state) = app.try_state::<LastFocusedNoteState>() {
        state.clear_if_matching(window_label);
    }
    if app.get_webview_window(CHEATSHEET_WINDOW_LABEL).is_none() {
        return;
    }
    let app_handle = app.clone();
    let destroyed_label = window_label.to_string();
    tauri::async_runtime::spawn_blocking(move || {
        let target = get_cheatsheet_target(&app_handle)
            .filter(|t| t.window_label != destroyed_label);
        emit_target_if_cheatsheet_open(&app_handle, target);
    });
}

/// Clears focus tracking when all note windows are closed.
pub fn on_all_note_windows_closed(app: &AppHandle) {
    if let Some(state) = app.try_state::<LastFocusedNoteState>() {
        state.clear();
    }
    emit_target_if_cheatsheet_open(app, None);
}

/// Refreshes the cheatsheet footer if a renamed note is currently the target.
pub fn notify_target_title_updated(app: &AppHandle, note_id: &str) {
    if app.get_webview_window(CHEATSHEET_WINDOW_LABEL).is_none() {
        return;
    }
    let app_handle = app.clone();
    let updated_id = note_id.to_string();
    tauri::async_runtime::spawn_blocking(move || {
        if let Some(target) = get_cheatsheet_target(&app_handle) {
            if target.note_id == updated_id {
                emit_target_if_cheatsheet_open(&app_handle, Some(target));
            }
        }
    });
}

/// Opens or focuses the standalone cheatsheet window. Must be invoked off the main UI thread
/// (via `tauri::async_runtime::spawn_blocking`) to prevent `wry#583` deadlocks.
pub fn open_cheatsheet_window_blocking(app: &AppHandle) -> Result<(), String> {
    if let Some(window) = app.get_webview_window(CHEATSHEET_WINDOW_LABEL) {
        crate::utility_reveal::focus_existing_utility_window(&window);
        return Ok(());
    }
    crate::utility_reveal::clear_pending(CHEATSHEET_WINDOW_LABEL);

    let active_work_area = get_cheatsheet_target(app)
        .and_then(|target| app.get_webview_window(&target.window_label))
        .and_then(|note_win| read_window_and_work_area(&note_win))
        .map(|(_win_rect, work_rect, scale)| (work_rect, scale));

    let win10_frame = crate::platform::uses_css_rounded_frame();
    let pad = if win10_frame {
        crate::platform::WIN10_POPUP_SHADOW_PAD
    } else {
        0.0
    };
    let outer_w = CHEATSHEET_WIDTH + 2.0 * pad;
    let outer_h = CHEATSHEET_HEIGHT + 2.0 * pad;
    let url = if win10_frame {
        "index.html?view=cheatsheet&frame=win10"
    } else {
        "index.html?view=cheatsheet"
    };

    let pending_gen = crate::utility_reveal::mark_pending(CHEATSHEET_WINDOW_LABEL);
    let mut builder =
        webview_window_builder(app, CHEATSHEET_WINDOW_LABEL, WebviewUrl::App(url.into()))
            .title(crate::i18n::cheatsheet_window_title(crate::i18n::current_language()))
            .visible(false)
            .inner_size(outer_w, outer_h)
            .min_inner_size(
                CHEATSHEET_MIN_WIDTH + 2.0 * pad,
                CHEATSHEET_MIN_HEIGHT + 2.0 * pad,
            )
            .decorations(false)
            .resizable(true)
            .maximizable(false)
            .always_on_top(true)
            .skip_taskbar(true);
    if active_work_area.is_none() {
        builder = builder.center();
    }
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
    let window = match builder.build() {
        Ok(win) => win,
        Err(error) => {
            crate::utility_reveal::clear_pending(CHEATSHEET_WINDOW_LABEL);
            return Err(error.to_string());
        }
    };

    crate::platform::apply_tool_window_style(&window);
    if !win10_frame {
        crate::platform::apply_rounded_window_corners(&window);
    }

    if let Some((work_rect, scale)) = active_work_area {
        let safe_scale = if scale.is_finite() && scale > 0.1 {
            scale
        } else {
            1.0
        };
        let w_px = (outer_w * safe_scale).round() as i32;
        let h_px = (outer_h * safe_scale).round() as i32;
        let cx = work_rect.x + ((work_rect.width - w_px) / 2).max(0);
        let cy = work_rect.y + ((work_rect.height - h_px) / 2).max(0);
        let _ = window.set_position(PhysicalPosition::new(cx, cy));
    }

    crate::utility_reveal::attach_and_schedule_fallback(app, &window, pending_gen);
    Ok(())
}

/// Spawns cheatsheet window creation/focus on a blocking worker thread so global shortcut
/// and tray callbacks never deadlock WebView2 creation.
pub fn open_cheatsheet_window_async(app: &AppHandle) {
    let app_handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _ = open_cheatsheet_window_blocking(&app_handle);
    });
}

pub fn close_cheatsheet_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(CHEATSHEET_WINDOW_LABEL) {
        let _ = window.close();
    }
}

pub fn insert_markdown_into_last_note_blocking(
    app: &AppHandle,
    payload: InsertMarkdownPayload,
) -> Result<CheatSheetTarget, String> {
    let target = get_cheatsheet_target(app).ok_or_else(|| crate::i18n::no_open_note_error().to_string())?;

    if let Some(dock) = app.try_state::<DockManager>() {
        dock.expand_window_if_hidden(
            app,
            &target.window_label,
            crate::telemetry::DockExpandTrigger::Toolbar,
        );
    }

    app.emit_to(&target.window_label, INSERT_MARKDOWN_EVENT, &payload)
        .map_err(|e| e.to_string())?;

    if let Some(win) = app.get_webview_window(&target.window_label) {
        let _ = app.run_on_main_thread(move || {
            let _ = win.show();
            let _ = win.unminimize();
            crate::platform::apply_sticky_window_style(&win);
            let _ = win.set_focus();
        });
    }

    if let Some(state) = app.try_state::<LastFocusedNoteState>() {
        state.set_focused(target.window_label.clone());
    }

    Ok(target)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn last_focused_note_state_tracks_and_clears_matching_label() {
        let state = LastFocusedNoteState::new();
        assert_eq!(state.get(), None);

        state.set_focused("note-abc".to_string());
        assert_eq!(state.get().as_deref(), Some("note-abc"));

        state.clear_if_matching("note-other");
        assert_eq!(state.get().as_deref(), Some("note-abc"));

        state.clear_if_matching("note-abc");
        assert_eq!(state.get(), None);

        state.set_focused("note-xyz".to_string());
        state.clear();
        assert_eq!(state.get(), None);
    }

    #[test]
    fn cheatsheet_payloads_serialize_in_camel_case() {
        let payload = InsertMarkdownPayload {
            prefix: "**".to_string(),
            suffix: Some("**".to_string()),
            placeholder: Some("加粗".to_string()),
            block: false,
        };
        let value = serde_json::to_value(&payload).expect("serialize insert payload");
        assert_eq!(
            value,
            serde_json::json!({
                "prefix": "**",
                "suffix": "**",
                "placeholder": "加粗",
                "block": false
            })
        );

        let target = CheatSheetTarget {
            window_label: "note-1".to_string(),
            note_id: "1".to_string(),
            title: "今日待办".to_string(),
        };
        let target_value = serde_json::to_value(&target).expect("serialize target");
        assert_eq!(
            target_value,
            serde_json::json!({
                "windowLabel": "note-1",
                "noteId": "1",
                "title": "今日待办"
            })
        );
    }
}
