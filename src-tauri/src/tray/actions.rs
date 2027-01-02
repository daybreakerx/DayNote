use std::collections::HashSet;

use daynote_core::{NotePatch, TabGroupPatch};
use tauri::{AppHandle, Manager};

use crate::commands::AppState;
use crate::dock::DockManager;
use crate::windows::{
    close_all_note_windows, close_note_window, close_window_by_label, emit_window_tabs_changed,
    focus_or_defer_reveal, open_group_window, open_note_window, restore_visible_windows,
    WindowHost, WindowRegistry,
};

use super::windows::{emit_tray_refresh, hide_tray_preview};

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
