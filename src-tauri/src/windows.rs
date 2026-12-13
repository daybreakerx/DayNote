use daynote_core::Note;
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};

use crate::platform;

pub fn window_label_for_note(id: &str) -> String {
    format!("note-{id}")
}

pub fn open_note_window(app: &AppHandle, note: &Note) -> Result<(), String> {
    let label = window_label_for_note(&note.meta.id);
    if let Some(existing) = app.get_webview_window(&label) {
        let _ = existing.show();
        let _ = existing.unminimize();
        let _ = existing.set_focus();
        return Ok(());
    }

    let url = WebviewUrl::App(format!("index.html?noteId={}", note.meta.id).into());
    let height = if note.meta.collapsed {
        44.0
    } else {
        note.meta.height.max(180.0)
    };

    let window = WebviewWindowBuilder::new(app, &label, url)
        .title("DayNote")
        .decorations(false)
        .resizable(true)
        .shadow(true)
        .always_on_top(note.meta.pinned)
        .inner_size(note.meta.width.max(240.0), height)
        .min_inner_size(240.0, 44.0)
        .position(note.meta.x, note.meta.y)
        .build()
        .map_err(|e| e.to_string())?;

    platform::apply_sticky_window_style(&window);
    Ok(())
}

pub fn close_note_window(app: &AppHandle, id: &str) {
    let label = window_label_for_note(id);
    if let Some(window) = app.get_webview_window(&label) {
        let _ = window.close();
    }
}
