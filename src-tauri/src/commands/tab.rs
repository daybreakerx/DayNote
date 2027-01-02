use daynote_core::{CreateNoteInput, NoteColor, NotePatch, TabGroupPatch};
use tauri::{AppHandle, Manager, State};

use crate::dock::DockManager;
use crate::settings::SettingsManager;
use crate::tray;
use crate::watcher;
use crate::windows::{
    build_window_tabs_payload, close_window_by_label, emit_window_tabs_changed,
    focus_or_defer_reveal, open_note_window, resolve_window_label, WindowHost, WindowRegistry,
    WindowTabsPayload,
};

use super::sync::notify_sync_local_urgent_change;
use super::AppState;

#[tauri::command]
pub async fn get_window_state(
    app: AppHandle,
    window_label: String,
) -> Result<WindowTabsPayload, String> {
    let label = resolve_window_label(&app, &window_label).unwrap_or(window_label);
    build_window_tabs_payload(&app, &label)
}

#[tauri::command]
pub async fn create_tab_in_window(
    app: AppHandle,
    window_label: String,
    color: Option<NoteColor>,
    visible_slots: Option<usize>,
) -> Result<WindowTabsPayload, String> {
    let app_handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let label = resolve_window_label(&app_handle, &window_label)
            .ok_or_else(|| format!("window not registered: {window_label}"))?;
        crate::note_popup::hide_note_popup_for_owner(&app_handle, &label);
        let registry = app_handle.state::<WindowRegistry>();
        let host = registry
            .host_for_label(&label)
            .ok_or_else(|| format!("window not registered: {label}"))?;

        let resolved_color = color.or_else(|| {
            app_handle
                .try_state::<SettingsManager>()
                .map(|m| m.default_note_color())
        });

        let group = {
            let state = app_handle.state::<AppState>();
            let store = state.store.lock().map_err(|e| e.to_string())?;
            let note = store
                .create_note(Some(CreateNoteInput {
                    color: resolved_color,
                    ..Default::default()
                }))
                .map_err(|e| e.to_string())?;
            let target_id = match &host {
                WindowHost::Single(id) => id.clone(),
                WindowHost::Group(gid) => gid.clone(),
            };
            store
                .merge_into_group_with_slots(
                    &target_id,
                    &[note.meta.id.clone()],
                    Some(&note.meta.id),
                    visible_slots,
                )
                .map_err(|e| e.to_string())?
        };

        watcher::mark_internal_write(&app_handle);
        notify_sync_local_urgent_change(&app_handle);
        registry.set_host(&label, WindowHost::Group(group.id.clone()));
        registry.set_group_members(&group.id, group.note_ids.clone());
        let payload = emit_window_tabs_changed(&app_handle, &label)?;
        tray::emit_tray_refresh(&app_handle);
        crate::telemetry::record_event(
            &app_handle,
            crate::telemetry::TelemetryEvent::TabAction(crate::telemetry::TabActionProps {
                action: crate::telemetry::TabActionKind::NewInGroup,
            }),
        );
        Ok(payload)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn switch_window_tab(
    app: AppHandle,
    window_label: String,
    note_id: String,
    visible_slots: Option<usize>,
) -> Result<WindowTabsPayload, String> {
    let label = resolve_window_label(&app, &window_label)
        .ok_or_else(|| format!("window not registered: {window_label}"))?;
    crate::note_popup::hide_note_popup_for_owner(&app, &label);
    let registry = app.state::<WindowRegistry>();
    let host = registry
        .host_for_label(&label)
        .ok_or_else(|| format!("window not registered: {label}"))?;

    let switched = if let WindowHost::Group(group_id) = host {
        let state = app.state::<AppState>();
        let store = state.store.lock().map_err(|e| e.to_string())?;
        let prev_active_id = store
            .get_tab_group(&group_id)
            .ok()
            .map(|g| g.active_note_id);
        let updated = store
            .activate_group_tab_with_slots(&group_id, &note_id, visible_slots)
            .map_err(|e| e.to_string())?;
        let changed = prev_active_id.as_deref() != Some(updated.active_note_id.as_str());
        registry.set_group_members(&updated.id, updated.note_ids);
        watcher::mark_internal_write(&app);
        changed
    } else {
        false
    };

    let payload = emit_window_tabs_changed(&app, &label)?;
    if switched {
        crate::telemetry::record_event(
            &app,
            crate::telemetry::TelemetryEvent::TabAction(crate::telemetry::TabActionProps {
                action: crate::telemetry::TabActionKind::Switch,
            }),
        );
    }
    Ok(payload)
}

#[tauri::command]
pub async fn reorder_window_tabs(
    app: AppHandle,
    window_label: String,
    ordered_note_ids: Vec<String>,
) -> Result<WindowTabsPayload, String> {
    let label = resolve_window_label(&app, &window_label)
        .ok_or_else(|| format!("window not registered: {window_label}"))?;
    crate::note_popup::hide_note_popup_for_owner(&app, &label);
    let registry = app.state::<WindowRegistry>();
    let host = registry
        .host_for_label(&label)
        .ok_or_else(|| format!("window not registered: {label}"))?;

    if let WindowHost::Group(group_id) = host {
        let state = app.state::<AppState>();
        let store = state.store.lock().map_err(|e| e.to_string())?;
        let updated = store
            .reorder_group_tabs(&group_id, &ordered_note_ids)
            .map_err(|e| e.to_string())?;
        registry.set_group_members(&updated.id, updated.note_ids);
        watcher::mark_internal_write(&app);
    }

    emit_window_tabs_changed(&app, &label)
}

#[tauri::command]
pub async fn detach_tab_to_window(
    app: AppHandle,
    window_label: String,
    note_id: String,
    x: Option<f64>,
    y: Option<f64>,
) -> Result<WindowTabsPayload, String> {
    let app_handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let label = resolve_window_label(&app_handle, &window_label)
            .ok_or_else(|| format!("window not registered: {window_label}"))?;
        crate::note_popup::hide_note_popup_for_owner(&app_handle, &label);
        let registry = app_handle.state::<WindowRegistry>();
        let host = registry
            .host_for_label(&label)
            .ok_or_else(|| format!("window not registered: {label}"))?;

        let WindowHost::Group(group_id) = host else {
            return Err(crate::i18n::pick(
                "单便签窗口无法拆出标签页",
                "Cannot detach a tab from a single-note window",
            )
            .to_string());
        };

        let outcome = {
            let state = app_handle.state::<AppState>();
            let store = state.store.lock().map_err(|e| e.to_string())?;
            store
                .detach_note_from_group(&group_id, &note_id, x, y, true)
                .map_err(|e| e.to_string())?
        };
        watcher::mark_internal_write(&app_handle);

        if let Some(remaining_group) = outcome.remaining_group {
            registry.set_group_members(&remaining_group.id, remaining_group.note_ids.clone());
        } else if let Some(dissolved_note) = outcome.dissolved_note {
            registry.remove_group_members(&group_id);
            registry.set_host(&label, WindowHost::Single(dissolved_note.meta.id));
        }

        let detached_label = open_note_window(&app_handle, &outcome.detached_note, false)?;
        focus_or_defer_reveal(&app_handle, &detached_label);

        let payload = emit_window_tabs_changed(&app_handle, &label)?;
        tray::emit_tray_refresh(&app_handle);
        crate::telemetry::record_event(
            &app_handle,
            crate::telemetry::TelemetryEvent::TabAction(crate::telemetry::TabActionProps {
                action: crate::telemetry::TabActionKind::Detach,
            }),
        );
        Ok(payload)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn close_tab_in_window(
    app: AppHandle,
    window_label: String,
    note_id: String,
) -> Result<(), String> {
    let app_handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let label = resolve_window_label(&app_handle, &window_label)
            .ok_or_else(|| format!("window not registered: {window_label}"))?;
        crate::note_popup::hide_note_popup_for_owner(&app_handle, &label);
        let registry = app_handle.state::<WindowRegistry>();
        let host = registry
            .host_for_label(&label)
            .ok_or_else(|| format!("window not registered: {label}"))?;

        match host {
            WindowHost::Single(single_id) => {
                {
                    let state = app_handle.state::<AppState>();
                    let store = state.store.lock().map_err(|e| e.to_string())?;
                    store
                        .patch_note(
                            &single_id,
                            NotePatch {
                                visible: Some(false),
                                ..Default::default()
                            },
                        )
                        .map_err(|e| e.to_string())?;
                }
                watcher::mark_internal_write(&app_handle);
                close_window_by_label(&app_handle, &label);
            }
            WindowHost::Group(group_id) => {
                let outcome = {
                    let state = app_handle.state::<AppState>();
                    let store = state.store.lock().map_err(|e| e.to_string())?;
                    store
                        .detach_note_from_group(&group_id, &note_id, None, None, false)
                        .map_err(|e| e.to_string())?
                };
                watcher::mark_internal_write(&app_handle);

                if let Some(remaining_group) = outcome.remaining_group {
                    registry
                        .set_group_members(&remaining_group.id, remaining_group.note_ids.clone());
                    let _ = emit_window_tabs_changed(&app_handle, &label);
                } else if let Some(dissolved_note) = outcome.dissolved_note {
                    registry.remove_group_members(&group_id);
                    registry.set_host(&label, WindowHost::Single(dissolved_note.meta.id));
                    let _ = emit_window_tabs_changed(&app_handle, &label);
                } else {
                    registry.remove_group_members(&group_id);
                    close_window_by_label(&app_handle, &label);
                }
            }
        }

        tray::emit_tray_refresh(&app_handle);
        Ok(())
    })
    .await
    .map_err(|e| e.to_string())?
}

pub(super) fn hide_window_notes_blocking(app: &AppHandle, window_label: &str) -> Result<(), String> {
    let label = resolve_window_label(app, window_label)
        .ok_or_else(|| format!("window not registered: {window_label}"))?;
    let registry = app.state::<WindowRegistry>();
    let host = registry
        .host_for_label(&label)
        .ok_or_else(|| format!("window not registered: {label}"))?;

    {
        let state = app.state::<AppState>();
        let store = state.store.lock().map_err(|e| e.to_string())?;
        match host {
            WindowHost::Single(note_id) => {
                store
                    .patch_note(
                        &note_id,
                        NotePatch {
                            visible: Some(false),
                            ..Default::default()
                        },
                    )
                    .map_err(|e| e.to_string())?;
            }
            WindowHost::Group(group_id) => {
                store
                    .patch_tab_group(
                        &group_id,
                        TabGroupPatch {
                            visible: Some(false),
                            ..Default::default()
                        },
                    )
                    .map_err(|e| e.to_string())?;
            }
        }
    }

    watcher::mark_internal_write(app);
    close_window_by_label(app, &label);
    tray::emit_tray_refresh(app);
    Ok(())
}

#[tauri::command]
pub async fn hide_window_notes(app: AppHandle, window_label: String) -> Result<(), String> {
    let app_handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        crate::note_popup::hide_note_popup_for_owner(&app_handle, &window_label);
        hide_window_notes_blocking(&app_handle, &window_label)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn merge_all_into_window(
    app: AppHandle,
    window_label: String,
) -> Result<WindowTabsPayload, String> {
    let app_handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let target_label = resolve_window_label(&app_handle, &window_label)
            .ok_or_else(|| format!("window not registered: {window_label}"))?;
        crate::note_popup::hide_note_popup_for_owner(&app_handle, &target_label);
        let registry = app_handle.state::<WindowRegistry>();
        let target_host = registry
            .host_for_label(&target_label)
            .ok_or_else(|| format!("window not registered: {target_label}"))?;

        let mut other_entries: Vec<(String, WindowHost)> = registry
            .all_entries()
            .into_iter()
            .filter(|(label, _)| {
                label != &target_label && app_handle.get_webview_window(label).is_some()
            })
            .collect();
        other_entries.sort_by(|a, b| a.0.cmp(&b.0));

        if other_entries.is_empty() {
            return build_window_tabs_payload(&app_handle, &target_label);
        }

        let group = {
            let state = app_handle.state::<AppState>();
            let store = state.store.lock().map_err(|e| e.to_string())?;

            let (target_id, target_active_id) = match &target_host {
                WindowHost::Single(note_id) => (note_id.clone(), note_id.clone()),
                WindowHost::Group(group_id) => {
                    let g = store.get_tab_group(group_id).map_err(|e| e.to_string())?;
                    (g.id, g.active_note_id)
                }
            };

            let mut incoming_ids: Vec<String> = Vec::new();
            for (_label, host) in &other_entries {
                match host {
                    WindowHost::Single(note_id) => incoming_ids.push(note_id.clone()),
                    WindowHost::Group(group_id) => {
                        if let Ok(g) = store.get_tab_group(group_id) {
                            incoming_ids.extend(g.note_ids);
                        }
                    }
                }
            }

            if incoming_ids.is_empty() {
                return build_window_tabs_payload(&app_handle, &target_label);
            }

            store
                .merge_into_group(&target_id, &incoming_ids, Some(&target_active_id))
                .map_err(|e| e.to_string())?
        };

        watcher::mark_internal_write(&app_handle);
        registry.set_host(&target_label, WindowHost::Group(group.id.clone()));
        registry.set_group_members(&group.id, group.note_ids.clone());

        for (other_label, other_host) in other_entries {
            if let WindowHost::Group(old_gid) = other_host {
                if old_gid != group.id {
                    registry.remove_group_members(&old_gid);
                }
            }
            close_window_by_label(&app_handle, &other_label);
        }

        let payload = emit_window_tabs_changed(&app_handle, &target_label)?;
        tray::emit_tray_refresh(&app_handle);
        crate::telemetry::record_event(
            &app_handle,
            crate::telemetry::TelemetryEvent::TabAction(crate::telemetry::TabActionProps {
                action: crate::telemetry::TabActionKind::Merge,
            }),
        );
        Ok(payload)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn patch_window_meta(
    app: AppHandle,
    dock: State<'_, DockManager>,
    window_label: String,
    pinned: Option<bool>,
    collapsed: Option<bool>,
) -> Result<WindowTabsPayload, String> {
    let label = resolve_window_label(&app, &window_label)
        .ok_or_else(|| format!("window not registered: {window_label}"))?;
    crate::note_popup::hide_note_popup_for_owner(&app, &label);
    let registry = app.state::<WindowRegistry>();
    let host = registry
        .host_for_label(&label)
        .ok_or_else(|| format!("window not registered: {label}"))?;

    {
        let state = app.state::<AppState>();
        let store = state.store.lock().map_err(|e| e.to_string())?;
        match host {
            WindowHost::Single(note_id) => {
                store
                    .patch_note(
                        &note_id,
                        NotePatch {
                            pinned,
                            collapsed,
                            ..Default::default()
                        },
                    )
                    .map_err(|e| e.to_string())?;
            }
            WindowHost::Group(group_id) => {
                store
                    .patch_tab_group(
                        &group_id,
                        TabGroupPatch {
                            pinned,
                            collapsed,
                            ..Default::default()
                        },
                    )
                    .map_err(|e| e.to_string())?;
            }
        }
    }

    watcher::mark_internal_write(&app);
    if collapsed == Some(false) {
        crate::note_popup::hide_note_popup_for_owner(&app, &label);
    }
    if pinned.is_some() || collapsed.is_some() {
        dock.update_flags(&app, &label, pinned, collapsed);
    }

    emit_window_tabs_changed(&app, &label)
}
