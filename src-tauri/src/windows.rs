use daynote_core::Note;
use tauri::{AppHandle, Manager, PhysicalPosition, WebviewUrl, WebviewWindowBuilder, WindowEvent};

use crate::dock::{
    clamp_window_to_monitors, compute_expanded_position, read_all_monitor_work_areas,
    read_window_and_work_area, DockManager, RectPx,
};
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
    let width = note.meta.width.max(240.0);
    let height = if note.meta.collapsed {
        44.0
    } else {
        note.meta.height.max(180.0)
    };
    let effective_topmost = note.meta.pinned || note.meta.dock_edge.is_some();

    let window = WebviewWindowBuilder::new(app, &label, url)
        .title("DayNote")
        .decorations(false)
        .resizable(true)
        .maximizable(false)
        .shadow(true)
        .always_on_top(effective_topmost)
        .inner_size(width, height)
        .min_inner_size(240.0, 44.0)
        .position(note.meta.x, note.meta.y)
        .build()
        .map_err(|e| e.to_string())?;

    platform::apply_sticky_window_style(&window);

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

    let dock_manager = app.state::<DockManager>().inner().clone();
    dock_manager.register_window(
        &note.meta.id,
        note.meta.dock_edge,
        note.meta.pinned,
        note.meta.collapsed,
    );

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

    Ok(())
}

pub fn close_note_window(app: &AppHandle, id: &str) {
    let label = window_label_for_note(id);
    if let Some(window) = app.get_webview_window(&label) {
        let _ = window.close();
    }
}
