use std::thread;
use std::time::Duration;

use daynote_core::{Note, NoteColor};
use serde::Serialize;
use tauri::window::Color;
use tauri::{AppHandle, Manager, PhysicalPosition, WebviewUrl, WebviewWindowBuilder, WindowEvent};

use crate::dock::{
    clamp_window_to_monitors, compute_expanded_position, read_all_monitor_work_areas,
    read_window_and_work_area, read_window_rect, DockManager, DockStatePayload, DockVisualState,
    RectPx,
};
use crate::platform;

const REVEAL_FALLBACK_TIMEOUT_MS: u64 = 1500;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct WindowBootstrapPayload<'a> {
    note: &'a Note,
    dock_state: DockStatePayload,
}

pub fn window_label_for_note(id: &str) -> String {
    format!("note-{id}")
}

fn note_background_color(color: NoteColor) -> (Color, &'static str) {
    match color {
        NoteColor::Yellow => (Color(0xFC, 0xF6, 0xCE, 0xFF), "#FCF6CE"),
        NoteColor::Pink => (Color(0xFC, 0xE4, 0xEC, 0xFF), "#FCE4EC"),
        NoteColor::Mint => (Color(0xE0, 0xF5, 0xEA, 0xFF), "#E0F5EA"),
        NoteColor::Sky => (Color(0xE1, 0xF2, 0xFE, 0xFF), "#E1F2FE"),
        NoteColor::Lavender => (Color(0xEF, 0xE7, 0xFE, 0xFF), "#EFE7FE"),
        NoteColor::Graphite => (Color(0x26, 0x28, 0x2C, 0xFF), "#26282C"),
    }
}

fn escape_js_json(json: &str) -> String {
    json.replace("</", "<\\/")
        .replace('\u{2028}', "\\u2028")
        .replace('\u{2029}', "\\u2029")
}

fn build_bootstrap_script(note: &Note, bg_hex: &str) -> String {
    let payload = WindowBootstrapPayload {
        note,
        dock_state: DockStatePayload {
            note_id: note.meta.id.clone(),
            dock_edge: note.meta.dock_edge,
            visual_state: if note.meta.dock_edge.is_some() {
                DockVisualState::Expanded
            } else {
                DockVisualState::Normal
            },
        },
    };
    let json = serde_json::to_string(&payload).unwrap_or_else(|_| "null".to_string());
    let safe_json = escape_js_json(&json);

    // Apply bg_hex both immediately (if documentElement exists) and on DOMContentLoaded
    // so non-yellow notes never flash the fallback stylesheet background.
    format!(
        "window.__DAYNOTE_BOOTSTRAP__ = {safe_json};\
         (function(){{\
           var applyBg = function(){{ if (document.documentElement) {{ document.documentElement.style.backgroundColor = '{bg_hex}'; }} }};\
           applyBg();\
           document.addEventListener('DOMContentLoaded', applyBg, {{ once: true }});\
         }})();"
    )
}

/// Idempotently reveals a hidden-during-boot window, applies platform taskbar suppression
/// after `show()` (required by Windows `ITaskbarList::DeleteTab`), and marks `DockManager` ready.
pub fn reveal_window_once(app: &AppHandle, note_id: &str, focus: bool) {
    let label = window_label_for_note(note_id);
    let Some(win) = app.get_webview_window(&label) else {
        return;
    };
    let dock_manager = app.state::<DockManager>();
    let already_revealed = dock_manager.is_revealed(note_id);

    if !already_revealed || focus {
        let _ = win.show();
        if focus {
            let _ = win.unminimize();
            let _ = win.set_focus();
        }
        platform::apply_sticky_window_style(&win);
    }

    let rect = read_window_rect(&win);
    dock_manager.mark_revealed(note_id, rect);
}

pub fn open_note_window(app: &AppHandle, note: &Note) -> Result<(), String> {
    let label = window_label_for_note(&note.meta.id);
    if app.get_webview_window(&label).is_some() {
        reveal_window_once(app, &note.meta.id, true);
        return Ok(());
    }

    let url = WebviewUrl::App(format!("index.html?noteId={}", note.meta.id).into());
    let width = note.meta.width.max(240.0);
    let height = if note.meta.collapsed {
        44.0
    } else {
        note.meta.height.max(180.0)
    };
    let effective_topmost = note.meta.pinned || note.meta.dock_edge.is_some();
    let (bg_color, bg_hex) = note_background_color(note.meta.color);
    let bootstrap_script = build_bootstrap_script(note, bg_hex);

    // Register before `build()` so an early frontend `reveal_note_window` IPC can never
    // race ahead of registration; clean up if `build()` fails.
    let dock_manager = app.state::<DockManager>().inner().clone();
    dock_manager.register_window(
        &note.meta.id,
        note.meta.dock_edge,
        note.meta.pinned,
        note.meta.collapsed,
        None,
    );

    let window = match WebviewWindowBuilder::new(app, &label, url)
        .title("DayNote")
        .visible(false)
        .skip_taskbar(true)
        .background_color(bg_color)
        .initialization_script(&bootstrap_script)
        .decorations(false)
        .resizable(true)
        .maximizable(false)
        .shadow(true)
        .always_on_top(effective_topmost)
        .inner_size(width, height)
        .min_inner_size(240.0, 44.0)
        .position(note.meta.x, note.meta.y)
        .build()
    {
        Ok(win) => win,
        Err(e) => {
            dock_manager.unregister_window(&note.meta.id);
            return Err(e.to_string());
        }
    };

    // Ensure restored windows are visible on an active monitor, and align docked notes cleanly.
    if let Some((win_rect, work_rect, _scale)) = read_window_and_work_area(&window) {
        if let Some(edge) = note.meta.dock_edge {
            let (ex, ey) = compute_expanded_position(win_rect, work_rect, edge);
            let _ = window.set_position(PhysicalPosition::new(ex, ey));
        } else {
            let monitors = read_all_monitor_work_areas(app);
            let (cx, cy) = clamp_window_to_monitors(
                RectPx {
                    x: win_rect.x,
                    y: win_rect.y,
                    width: win_rect.width,
                    height: win_rect.height,
                },
                &monitors,
            );
            if cx != win_rect.x || cy != win_rect.y {
                let _ = window.set_position(PhysicalPosition::new(cx, cy));
            }
        }
    }

    if let Some(initial_rect) = read_window_rect(&window) {
        dock_manager.set_last_known_rect(&note.meta.id, initial_rect);
    }

    let note_id = note.meta.id.clone();
    window.on_window_event(move |event| match event {
        WindowEvent::Moved(_) | WindowEvent::Resized(_) => {
            dock_manager.on_window_moved_or_resized(&note_id);
        }
        WindowEvent::Destroyed => {
            dock_manager.unregister_window(&note_id);
        }
        _ => {}
    });

    // Safety fallback: guarantee the window becomes visible even if frontend reveal never fires.
    let fallback_app = app.clone();
    let fallback_id = note.meta.id.clone();
    thread::spawn(move || {
        thread::sleep(Duration::from_millis(REVEAL_FALLBACK_TIMEOUT_MS));
        if !fallback_app.state::<DockManager>().is_revealed(&fallback_id) {
            reveal_window_once(&fallback_app, &fallback_id, false);
        }
    });

    Ok(())
}

pub fn close_note_window(app: &AppHandle, id: &str) {
    let label = window_label_for_note(id);
    if let Some(window) = app.get_webview_window(&label) {
        let _ = window.close();
    }
}
