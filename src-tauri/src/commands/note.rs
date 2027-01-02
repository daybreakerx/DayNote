use std::collections::HashMap;

use daynote_core::{CreateNoteInput, DockEdge, Note, NotePatch, TabGroupPatch};
use tauri::{AppHandle, Manager, State, WebviewWindow};

use crate::cheatsheet::{self, CheatSheetTarget, InsertMarkdownPayload};
use crate::dock::{
    compute_new_note_position, dockable_edges_for, logical_rect_from_physical, note_logical_rect,
    read_all_monitor_full_rects, read_monitor_full_rect, read_window_and_work_area, DockManager,
    LogicalRect, RectPx,
};
use crate::settings::{NewNoteMode, SettingsManager};
use crate::tray;
use crate::watcher;
use crate::windows::{
    close_note_window, close_window_by_label, emit_window_tabs_changed,
    find_preferred_visible_window_label, focus_or_defer_reveal, open_note_window,
    resolve_window_label, WindowHost, WindowRegistry,
};

use super::sync::{notify_sync_local_content_change, notify_sync_local_urgent_change};
use super::tab::hide_window_notes_blocking;
use super::AppState;

fn save_seq_is_stale(
    seqs: &HashMap<String, HashMap<String, u64>>,
    window_label: &str,
    note_id: &str,
    seq: u64,
) -> bool {
    seqs.get(window_label)
        .and_then(|m| m.get(note_id))
        .copied()
        .unwrap_or(0)
        >= seq
}

fn record_save_seq(
    seqs: &mut HashMap<String, HashMap<String, u64>>,
    window_label: &str,
    note_id: &str,
    seq: u64,
) {
    seqs.entry(window_label.to_string())
        .or_default()
        .insert(note_id.to_string(), seq);
}

fn resolve_creation_work_area(
    app: &AppHandle,
    anchor_note_id: Option<&str>,
) -> (LogicalRect, Vec<DockEdge>) {
    let all_full_monitors = read_all_monitor_full_rects(app);
    let mut physical: Option<(RectPx, RectPx, f64)> = None;
    if let Some(anchor_id) = anchor_note_id {
        if let Some(label) = resolve_window_label(app, anchor_id) {
            if let Some(window) = app.get_webview_window(&label) {
                if let Some((_win_rect, work_rect, scale)) = read_window_and_work_area(&window) {
                    let full_rect = read_monitor_full_rect(&window).unwrap_or(work_rect);
                    physical = Some((work_rect, full_rect, scale));
                }
            }
        }
    }
    if physical.is_none() {
        let monitor = app.primary_monitor().ok().flatten().or_else(|| {
            app.available_monitors().ok().and_then(|mut monitors| {
                if monitors.is_empty() {
                    None
                } else {
                    Some(monitors.remove(0))
                }
            })
        });
        if let Some(monitor) = monitor {
            let work_area = monitor.work_area();
            let pos = monitor.position();
            let size = monitor.size();
            physical = Some((
                RectPx {
                    x: work_area.position.x,
                    y: work_area.position.y,
                    width: work_area.size.width as i32,
                    height: work_area.size.height as i32,
                },
                RectPx {
                    x: pos.x,
                    y: pos.y,
                    width: size.width as i32,
                    height: size.height as i32,
                },
                monitor.scale_factor(),
            ));
        }
    }
    let default_rect = RectPx {
        x: 0,
        y: 0,
        width: 1920,
        height: 1040,
    };
    let (work_phys, full_phys, scale) = physical.unwrap_or((default_rect, default_rect, 1.0));
    let work_logical = logical_rect_from_physical(work_phys, scale);
    let dockable = if all_full_monitors.is_empty() {
        vec![DockEdge::Left, DockEdge::Right, DockEdge::Top]
    } else {
        dockable_edges_for(full_phys, &all_full_monitors)
    };
    (work_logical, dockable)
}

pub fn create_note_and_open(
    app: &AppHandle,
    input: Option<CreateNoteInput>,
) -> Result<Note, String> {
    create_note_and_open_with_options(app, input, true)
}

pub fn create_note_and_open_with_options(
    app: &AppHandle,
    input: Option<CreateNoteInput>,
    auto_focus_title: bool,
) -> Result<Note, String> {
    let state = app.state::<AppState>();
    let mut adjusted = input.unwrap_or_default();
    let new_note_mode = app
        .try_state::<SettingsManager>()
        .map(|manager| manager.new_note_mode())
        .unwrap_or_default();
    if adjusted.color.is_none() {
        if let Some(manager) = app.try_state::<SettingsManager>() {
            adjusted.color = Some(manager.default_note_color());
        }
    }

    // When `NewNoteMode::Tab` is active and no explicit coordinates were requested,
    // add the newly created note as a tab inside the preferred visible sticky window.
    if new_note_mode == NewNoteMode::Tab && adjusted.x.is_none() && adjusted.y.is_none() {
        let preferred_label = adjusted
            .anchor_note_id
            .as_deref()
            .and_then(|anchor_id| resolve_window_label(app, anchor_id))
            .filter(|label| {
                app.get_webview_window(label)
                    .and_then(|win| win.is_visible().ok())
                    .unwrap_or(false)
                    || app
                        .try_state::<DockManager>()
                        .is_some_and(|dock| dock.is_docked_hidden(label))
            })
            .or_else(|| find_preferred_visible_window_label(app));

        if let Some(target_label) = preferred_label {
            let registry = app.state::<WindowRegistry>();
            if let Some(target_host) = registry.host_for_label(&target_label) {
                let (note, group) = {
                    let store = state.store.lock().map_err(|e| e.to_string())?;
                    let note = store
                        .create_note_with_default_prefix(
                            Some(adjusted),
                            crate::i18n::default_note_title_prefix(),
                        )
                        .map_err(|e| crate::i18n::format_core_error(&e))?;
                    let target_id = match &target_host {
                        WindowHost::Single(id) => id.clone(),
                        WindowHost::Group(gid) => gid.clone(),
                    };
                    let group = store
                        .merge_into_group(&target_id, &[note.meta.id.clone()], Some(&note.meta.id))
                        .map_err(|e| e.to_string())?;
                    (note, group)
                };
                watcher::mark_internal_write(app);
                notify_sync_local_urgent_change(app);
                registry.set_host(&target_label, WindowHost::Group(group.id.clone()));
                registry.set_group_members(&group.id, group.note_ids.clone());
                let _ = emit_window_tabs_changed(app, &target_label);
                app.state::<DockManager>().expand_window_if_hidden(
                    app,
                    &target_label,
                    crate::telemetry::DockExpandTrigger::Toolbar,
                );
                focus_or_defer_reveal(app, &target_label);
                tray::emit_tray_refresh(app);
                crate::telemetry::record_event(
                    app,
                    crate::telemetry::TelemetryEvent::TabAction(
                        crate::telemetry::TabActionProps {
                            action: crate::telemetry::TabActionKind::NewInGroup,
                        },
                    ),
                );
                return Ok(note);
            }
        }
    }

    let existing_notes = {
        let store = state.store.lock().map_err(|e| e.to_string())?;
        store.list_notes().map_err(|e| e.to_string())?
    };

    if adjusted.x.is_none() || adjusted.y.is_none() {
        let width = adjusted.width.unwrap_or(320.0).max(240.0);
        let height = adjusted.height.unwrap_or(360.0).max(180.0);
        let anchor_rect = adjusted.anchor_note_id.as_deref().and_then(|anchor_id| {
            existing_notes
                .iter()
                .find(|note| note.meta.id == anchor_id)
                .map(note_logical_rect)
        });
        let existing_rects: Vec<LogicalRect> =
            existing_notes.iter().map(note_logical_rect).collect();
        let (work_area, dockable_edges) =
            resolve_creation_work_area(app, adjusted.anchor_note_id.as_deref());
        let (computed_x, computed_y) = compute_new_note_position(
            width,
            height,
            anchor_rect,
            &existing_rects,
            work_area,
            &dockable_edges,
        );
        if adjusted.x.is_none() {
            adjusted.x = Some(computed_x);
        }
        if adjusted.y.is_none() {
            adjusted.y = Some(computed_y);
        }
    }

    let note = {
        let store = state.store.lock().map_err(|e| e.to_string())?;
        store
            .create_note_with_default_prefix(
                Some(adjusted),
                crate::i18n::default_note_title_prefix(),
            )
            .map_err(|e| crate::i18n::format_core_error(&e))?
    };
    watcher::mark_internal_write(app);
    notify_sync_local_urgent_change(app);
    let _ = open_note_window(app, &note, auto_focus_title)?;
    tray::emit_tray_refresh(app);
    Ok(note)
}

#[tauri::command]
pub async fn list_notes(app: AppHandle) -> Result<Vec<Note>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let store = state.store.lock().map_err(|e| e.to_string())?;
        store
            .list_notes()
            .map_err(|e| crate::i18n::format_core_error(&e))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Lightweight title list backed solely by `.daynote/meta.json` (zero `.md` disk reads).
#[tauri::command]
pub async fn list_note_titles(app: AppHandle) -> Result<Vec<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let store = state.store.lock().map_err(|e| e.to_string())?;
        let records = store
            .list_records()
            .map_err(|e| crate::i18n::format_core_error(&e))?;
        Ok(records
            .into_iter()
            .map(|r| r.meta.title)
            .filter(|t| !t.is_empty())
            .collect())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn get_note(app: AppHandle, id: String) -> Result<Note, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let store = state.store.lock().map_err(|e| e.to_string())?;
        store
            .get_note(&id)
            .map_err(|e| crate::i18n::format_core_error(&e))
    })
    .await
    .map_err(|e| e.to_string())?
}

fn create_local_note_only(app: &AppHandle, input: Option<CreateNoteInput>) -> Result<Note, String> {
    let state = app.state::<AppState>();
    let note = {
        let store = state.store.lock().map_err(|e| e.to_string())?;
        let created = store
            .create_note_with_default_prefix(
                Some(input.unwrap_or_default()),
                crate::i18n::default_note_title_prefix(),
            )
            .map_err(|e| crate::i18n::format_core_error(&e))?;
        // Background backup copies start hidden so they are not auto-opened on restart.
        store
            .patch_note(
                &created.meta.id,
                NotePatch {
                    visible: Some(false),
                    ..Default::default()
                },
            )
            .map_err(|e| e.to_string())?
    };
    watcher::mark_internal_write(app);
    notify_sync_local_urgent_change(app);
    tray::emit_tray_refresh(app);
    Ok(note)
}

/// Must be `async fn` so Tauri runs it off the Win32 main UI thread, preventing the
/// classic WebView2 `wry#583` deadlock when calling `WebviewWindowBuilder::build()`.
#[tauri::command]
pub async fn create_note(
    app: AppHandle,
    input: Option<CreateNoteInput>,
    open_window: Option<bool>,
) -> Result<Note, String> {
    let app_handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        if open_window.unwrap_or(true) {
            create_note_and_open(&app_handle, input)
        } else {
            create_local_note_only(&app_handle, input)
        }
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn rename_note(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    title: String,
) -> Result<Note, String> {
    let trimmed = title.trim();
    if trimmed.is_empty() {
        return Err(
            crate::i18n::pick("便签名称不能为空", "Note title cannot be empty").to_string(),
        );
    }
    let note = {
        let store = state.store.lock().map_err(|e| e.to_string())?;
        store
            .rename_note(&id, trimmed)
            .map_err(|e| crate::i18n::format_core_error(&e))?
    };
    watcher::mark_internal_write(&app);
    notify_sync_local_urgent_change(&app);
    if let Some(label) = resolve_window_label(&app, &id) {
        let _ = emit_window_tabs_changed(&app, &label);
    }
    tray::emit_tray_refresh(&app);
    cheatsheet::notify_target_title_updated(&app, &id);
    Ok(note)
}

#[tauri::command]
pub async fn patch_note(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, AppState>,
    dock: State<'_, DockManager>,
    id: String,
    patch: NotePatch,
    save_seq: Option<u64>,
) -> Result<Note, String> {
    let pinned_changed = patch.pinned;
    let collapsed_changed = patch.collapsed;
    let visible_changed = patch.visible;
    let color_changed = patch.color.is_some();
    let content_changed = patch.content.is_some();
    let urgent_sync_changed =
        patch.color.is_some() || patch.starred.is_some() || patch.mcp_visible.is_some();

    let window_label = window.label();
    let (note, hosting_group) = {
        // Hold seq guard across the store write so monotonic saveSeq writes can never
        // be overwritten out of order by an older in-flight write; only record the
        // watermark AFTER the store write succeeds so failed writes can retry.
        let mut seqs = state.buffer_save_seqs.lock().map_err(|e| e.to_string())?;
        if let Some(seq) = save_seq {
            if save_seq_is_stale(&seqs, window_label, &id, seq) {
                let store = state.store.lock().map_err(|e| e.to_string())?;
                return store.get_note(&id).map_err(|e| e.to_string());
            }
        }
        let (note, group) = {
            let store = state.store.lock().map_err(|e| e.to_string())?;
            let note = store.patch_note(&id, patch).map_err(|e| e.to_string())?;
            let group = store.find_group_for_note(&id).ok().flatten();
            if let Some(ref g) = group {
                if pinned_changed.is_some() || collapsed_changed.is_some() {
                    let _ = store.patch_tab_group(
                        &g.id,
                        TabGroupPatch {
                            pinned: pinned_changed,
                            collapsed: collapsed_changed,
                            ..Default::default()
                        },
                    );
                }
            }
            (note, group)
        };
        if let Some(seq) = save_seq {
            record_save_seq(&mut seqs, window_label, &id, seq);
        }
        (note, group)
    };
    watcher::mark_internal_write(&app);

    let hosting_label = resolve_window_label(&app, &id);

    if pinned_changed.is_some() || collapsed_changed.is_some() {
        if let Some(ref label) = hosting_label {
            dock.update_flags(&app, label, pinned_changed, collapsed_changed);
        }
    }

    if visible_changed == Some(false) {
        if hosting_group.is_some() {
            let _ = tray::hide_note_from_tray_blocking(&app, &id);
        } else {
            close_note_window(&app, &id);
            tray::emit_tray_refresh(&app);
        }
    } else if visible_changed == Some(true) {
        let _ = open_note_window(&app, &note, false);
        tray::emit_tray_refresh(&app);
    } else if color_changed || pinned_changed.is_some() || collapsed_changed.is_some() {
        if let Some(ref label) = hosting_label {
            let _ = emit_window_tabs_changed(&app, label);
        }
        if color_changed {
            tray::emit_tray_refresh(&app);
        }
    }
    if urgent_sync_changed {
        notify_sync_local_urgent_change(&app);
    } else if content_changed {
        notify_sync_local_content_change(&app);
    }
    Ok(note)
}

#[tauri::command]
pub async fn hide_note(app: AppHandle, id: String) -> Result<(), String> {
    let app_handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        if app_handle
            .state::<WindowRegistry>()
            .host_for_label(&id)
            .is_some()
        {
            return hide_window_notes_blocking(&app_handle, &id);
        }
        tray::hide_note_from_tray_blocking(&app_handle, &id)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn delete_note(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<(), String> {
    let prev_group = {
        let store = state.store.lock().map_err(|e| e.to_string())?;
        let prev_group = store.find_group_for_note(&id).ok().flatten();
        store.delete_note(&id).map_err(|e| e.to_string())?;
        prev_group
    };
    watcher::mark_internal_write(&app);
    notify_sync_local_urgent_change(&app);

    if let Some(group) = prev_group {
        let registry = app.state::<WindowRegistry>();
        if let Some(label) = registry.label_for_group(&group.id) {
            crate::note_popup::hide_note_popup_for_owner(&app, &label);
            let remaining_group = {
                let store = state.store.lock().map_err(|e| e.to_string())?;
                store.get_tab_group(&group.id).ok()
            };
            if let Some(updated_group) = remaining_group {
                registry.set_group_members(&updated_group.id, updated_group.note_ids.clone());
                let _ = emit_window_tabs_changed(&app, &label);
            } else {
                let remaining_ids: Vec<String> =
                    group.note_ids.into_iter().filter(|nid| nid != &id).collect();
                registry.remove_group_members(&group.id);
                if remaining_ids.len() == 1 {
                    registry.set_host(&label, WindowHost::Single(remaining_ids[0].clone()));
                    let _ = emit_window_tabs_changed(&app, &label);
                } else {
                    close_window_by_label(&app, &label);
                }
            }
        }
    } else {
        close_note_window(&app, &id);
    }

    tray::emit_tray_refresh(&app);
    Ok(())
}

#[tauri::command]
pub async fn open_cheatsheet_window(app: AppHandle) -> Result<(), String> {
    let app_handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        cheatsheet::open_cheatsheet_window_blocking(&app_handle)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn close_cheatsheet_window(app: AppHandle) -> Result<(), String> {
    cheatsheet::close_cheatsheet_window(&app);
    Ok(())
}

#[tauri::command]
pub async fn get_cheatsheet_target(app: AppHandle) -> Result<Option<CheatSheetTarget>, String> {
    let app_handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || cheatsheet::get_cheatsheet_target(&app_handle))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn insert_markdown_into_last_note(
    app: AppHandle,
    payload: InsertMarkdownPayload,
) -> Result<CheatSheetTarget, String> {
    let app_handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        cheatsheet::insert_markdown_into_last_note_blocking(&app_handle, payload)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveImageResult {
    pub rel_path: String,
    pub file_name: String,
}

#[tauri::command]
pub async fn open_or_create_note_by_title(
    app: AppHandle,
    title: String,
    anchor_note_id: Option<String>,
) -> Result<Note, String> {
    let app_handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let trimmed = title.trim().to_string();
        if trimmed.is_empty() {
            return Err("双链目标名称不能为空".to_string());
        }
        let existing = {
            let state = app_handle.state::<AppState>();
            let store = state.store.lock().map_err(|e| e.to_string())?;
            store
                .find_note_by_title(&trimmed)
                .map_err(|e| e.to_string())?
        };

        if let Some(note) = existing {
            tray::focus_note_blocking(&app_handle, &note.meta.id)?;
            let updated = {
                let state = app_handle.state::<AppState>();
                let store = state.store.lock().map_err(|e| e.to_string())?;
                store.get_note(&note.meta.id).map_err(|e| e.to_string())?
            };
            return Ok(updated);
        }

        create_note_and_open_with_options(
            &app_handle,
            Some(CreateNoteInput {
                title: Some(trimmed),
                anchor_note_id,
                ..Default::default()
            }),
            false,
        )
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn save_pasted_image(
    state: State<'_, AppState>,
    mime_type: String,
    bytes: Vec<u8>,
) -> Result<SaveImageResult, String> {
    let store = state.store.lock().map_err(|e| e.to_string())?;
    let (rel_path, file_name) = store
        .save_image_asset(&mime_type, &bytes)
        .map_err(|e| crate::i18n::format_core_error(&e))?;
    Ok(SaveImageResult {
        rel_path,
        file_name,
    })
}

#[tauri::command]
pub async fn read_note_image(
    state: State<'_, AppState>,
    rel_path: String,
) -> Result<String, String> {
    let store = state.store.lock().map_err(|e| e.to_string())?;
    let (mime, bytes) = store
        .read_image_asset(&rel_path)
        .map_err(|e| crate::i18n::format_core_error(&e))?;
    Ok(format!("data:{mime};base64,{}", encode_base64(&bytes)))
}

fn encode_base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(((input.len() + 2) / 3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((triple >> 6) & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(triple & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

#[cfg(test)]
mod buffer_seq_tests {
    use super::*;

    #[test]
    fn failed_write_does_not_advance_watermark_and_window_namespaces_are_isolated() {
        let mut seqs = HashMap::new();
        // Simulate a failed store write for seq=2: record_save_seq is not called on Err.
        assert!(!save_seq_is_stale(&seqs, "win-1", "note-1", 2));
        record_save_seq(&mut seqs, "win-1", "note-1", 1);
        // Retry with seq=2 after failure must not be treated as stale.
        assert!(!save_seq_is_stale(&seqs, "win-1", "note-1", 2));
        record_save_seq(&mut seqs, "win-1", "note-1", 2);
        assert!(save_seq_is_stale(&seqs, "win-1", "note-1", 2));
        assert!(save_seq_is_stale(&seqs, "win-1", "note-1", 1));

        // Another window (or cleared window namespace on reopen) starts fresh.
        assert!(!save_seq_is_stale(&seqs, "win-2", "note-1", 1));
        seqs.remove("win-1");
        assert!(!save_seq_is_stale(&seqs, "win-1", "note-1", 1));
    }
}
