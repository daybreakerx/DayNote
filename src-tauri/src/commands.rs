use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;

use daynote_core::{
    resolve_cleanup_asset_path, scan_unreferenced_assets as core_scan_unreferenced_assets,
    CreateNoteInput, DirectorySwitchMode, DockEdge, Note, NoteColor, NotePatch, NoteStore,
    TabGroupPatch, UnreferencedAssetsScan, DEFAULT_ASSET_CLEANUP_GRACE_PERIOD,
};
use tauri::{AppHandle, Emitter, Manager, State, WebviewWindow};
use tauri_plugin_dialog::DialogExt;

use crate::cheatsheet::{self, CheatSheetTarget, InsertMarkdownPayload};
use crate::dock::{
    compute_new_note_position, dockable_edges_for, logical_rect_from_physical, note_logical_rect,
    read_all_monitor_full_rects, read_monitor_full_rect, read_window_and_work_area, DockManager,
    DockStatePayload, LogicalRect, RectPx,
};
use crate::platform;
use crate::settings::{
    self, DockHideMode, NewNoteMode, SettingsManager, SettingsSnapshot, ShortcutAction,
    ShortcutCheckResult, ShortcutConfig, SETTINGS_CHANGED_EVENT,
};
use crate::tray;
use crate::updater::{self, UpdateStatusPayload, UpdaterManager};
use crate::utility_reveal;
use crate::watcher::{self, NotesWatcher};
use crate::windows::{
    build_window_tabs_payload, close_note_window, close_window_by_label,
    emit_window_tabs_changed, find_preferred_visible_window_label, open_note_window,
    focus_or_defer_reveal, resolve_window_label, restore_visible_windows, reveal_window_once,
    WindowHost, WindowRegistry,
    WindowTabsPayload,
};

pub struct AppState {
    pub store: Mutex<NoteStore>,
    pub buffer_save_seqs: Mutex<HashMap<String, HashMap<String, u64>>>,
}

fn is_privileged_window_label(label: &str) -> bool {
    matches!(
        label,
        crate::settings::SETTINGS_WINDOW_LABEL | crate::tray::TRAY_MENU_LABEL | "tray"
    )
}

fn is_recovery_window_label(label: &str) -> bool {
    label == crate::recovery::RECOVERY_WINDOW_LABEL
}

fn ensure_privileged_window(window: &WebviewWindow) -> Result<(), String> {
    if is_privileged_window_label(window.label()) {
        Ok(())
    } else {
        Err(crate::i18n::pick(
            "当前窗口无权执行此应用级操作",
            "This window is not authorized to perform this application-level operation",
        )
        .to_string())
    }
}

fn ensure_recovery_window(window: &WebviewWindow) -> Result<(), String> {
    if is_recovery_window_label(window.label()) {
        Ok(())
    } else {
        Err(crate::i18n::pick(
            "当前窗口无权执行安全模式恢复操作",
            "This window is not authorized to perform Safe Mode recovery actions",
        )
        .to_string())
    }
}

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

    #[test]
    fn privileged_window_label_allows_only_settings_and_tray() {
        assert!(is_privileged_window_label("settings"));
        assert!(is_privileged_window_label("tray-menu"));
        assert!(is_privileged_window_label("tray"));
        assert!(!is_privileged_window_label("note-win-1"));
        assert!(!is_privileged_window_label("doc-1"));
        assert!(!is_privileged_window_label("note-popup"));
        assert!(!is_privileged_window_label("cheatsheet"));
        assert!(!is_privileged_window_label("updater"));
        assert!(!is_privileged_window_label("tray-preview"));
        assert!(!is_privileged_window_label("recovery"));
        assert!(is_recovery_window_label("recovery"));
        assert!(!is_recovery_window_label("settings"));
        assert!(!is_recovery_window_label("note-win-1"));
    }

    #[test]
    fn filter_live_unreferenced_targets_excludes_newly_referenced_assets() {
        let dir = std::env::temp_dir().join(format!(
            "daynote-live-unreferenced-test-{}",
            uuid::Uuid::new_v4().simple()
        ));
        let assets = dir.join("assets");
        std::fs::create_dir_all(&assets).unwrap();
        std::fs::write(assets.join("still-orphan.png"), b"a").unwrap();
        std::fs::write(assets.join("relinked.png"), b"b").unwrap();
        // User re-referenced `relinked.png` between scan and trash click
        std::fs::write(dir.join("Note.md"), "![ok](assets/relinked.png)").unwrap();

        let safe = filter_live_unreferenced_targets(
            &dir,
            vec![
                "assets/still-orphan.png".to_string(),
                "assets/relinked.png".to_string(),
            ],
        )
        .unwrap();
        assert_eq!(safe, vec!["assets/still-orphan.png".to_string()]);
        let _ = std::fs::remove_dir_all(&dir);
    }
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
                        .create_note_with_default_prefix(Some(adjusted), crate::i18n::default_note_title_prefix())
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
                app.state::<DockManager>()
                    .expand_window_if_hidden(app, &target_label);
                focus_or_defer_reveal(app, &target_label);
                tray::emit_tray_refresh(app);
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
            .create_note_with_default_prefix(Some(adjusted), crate::i18n::default_note_title_prefix())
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

fn create_local_note_only(
    app: &AppHandle,
    input: Option<CreateNoteInput>,
) -> Result<Note, String> {
    let state = app.state::<AppState>();
    let note = {
        let store = state.store.lock().map_err(|e| e.to_string())?;
        let created = store
            .create_note_with_default_prefix(Some(input.unwrap_or_default()), crate::i18n::default_note_title_prefix())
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
pub async fn reveal_note_window(app: AppHandle, id: String) -> Result<(), String> {
    reveal_window_once(&app, &id, false);
    Ok(())
}

#[tauri::command]
pub async fn reveal_utility_window(app: AppHandle, window: WebviewWindow) -> Result<(), String> {
    let _ = &app;
    utility_reveal::reveal_utility_window(&window)
}

#[derive(Debug, Clone, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeTooltipRequest {
    pub tooltip_id: String,
    pub content: String,
    pub shortcut: Option<String>,
    pub anchor_x: f64,
    pub anchor_width: f64,
    pub window_height: f64,
    pub align: String,          // "start" | "center" | "end"
    pub preferred_side: String, // "top" | "bottom" | "left" | "right"
}

#[tauri::command]
pub async fn show_native_tooltip(
    app: AppHandle,
    window: WebviewWindow,
    request: NativeTooltipRequest,
) -> Result<bool, String> {
    let content = request.content.trim().to_string();
    if content.is_empty() {
        platform::hide_native_tooltip(&app, window.label(), Some(&request.tooltip_id));
        return Ok(cfg!(target_os = "windows"));
    }

    let inner_pos = window.inner_position().map_err(|e| e.to_string())?;
    let inner_size = window.inner_size().map_err(|e| e.to_string())?;
    let raw_scale = window.scale_factor().unwrap_or(1.0);
    let fallback_scale = if raw_scale.is_finite() && raw_scale > 0.1 {
        raw_scale
    } else {
        1.0
    };

    let (work_rect, scale) = if let Some((_win_rect, work, work_scale)) =
        read_window_and_work_area(&window)
    {
        let safe_scale = if work_scale.is_finite() && work_scale > 0.1 {
            work_scale
        } else {
            fallback_scale
        };
        (work, safe_scale)
    } else if let Some(monitor) = app.primary_monitor().ok().flatten() {
        let wa = monitor.work_area();
        let m_scale = monitor.scale_factor();
        let safe_scale = if m_scale.is_finite() && m_scale > 0.1 {
            m_scale
        } else {
            fallback_scale
        };
        (
            RectPx {
                x: wa.position.x,
                y: wa.position.y,
                width: wa.size.width as i32,
                height: wa.size.height as i32,
            },
            safe_scale,
        )
    } else {
        (
            RectPx {
                x: 0,
                y: 0,
                width: 1920,
                height: 1080,
            },
            fallback_scale,
        )
    };

    let anchor_x_phys = inner_pos.x + (request.anchor_x * scale).round() as i32;
    let anchor_w_phys = (request.anchor_width * scale).round().max(1.0) as i32;
    let win_top_phys = inner_pos.y;
    let win_height_phys = if inner_size.height > 0 {
        inner_size.height as i32
    } else {
        (request.window_height.max(1.0) * scale).round() as i32
    };
    let win_bottom_phys = inner_pos.y + win_height_phys;

    let shortcut = request
        .shortcut
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let visual = platform::NativeTooltipVisual {
        owner_label: window.label().to_string(),
        tooltip_id: request.tooltip_id,
        content,
        shortcut,
        anchor_x_phys,
        anchor_w_phys,
        win_top_phys,
        win_bottom_phys,
        work_x: work_rect.x,
        work_y: work_rect.y,
        work_width: work_rect.width,
        work_height: work_rect.height,
        scale,
        align: platform::NativeTooltipAlign::from_str_lossy(&request.align),
        preferred_side: platform::NativeTooltipSide::from_str_lossy(&request.preferred_side),
    };

    platform::show_native_tooltip(&app, visual)
}

#[tauri::command]
pub async fn hide_native_tooltip(
    app: AppHandle,
    window: WebviewWindow,
    tooltip_id: Option<String>,
) -> Result<(), String> {
    platform::hide_native_tooltip(&app, window.label(), tooltip_id.as_deref());
    Ok(())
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
        return Err(crate::i18n::pick("便签名称不能为空", "Note title cannot be empty").to_string());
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
                let remaining_ids: Vec<String> = group
                    .note_ids
                    .into_iter()
                    .filter(|nid| nid != &id)
                    .collect();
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

fn resolve_note_for_id_or_label(app: &AppHandle, id_or_label: &str) -> Result<Note, String> {
    let state = app.state::<AppState>();
    let registry = app.state::<WindowRegistry>();
    if let Some(host) = registry.host_for_label(id_or_label) {
        let store = state.store.lock().map_err(|e| e.to_string())?;
        return match host {
            WindowHost::Single(note_id) => store.get_note(&note_id).map_err(|e| e.to_string()),
            WindowHost::Group(group_id) => {
                let group = store.get_tab_group(&group_id).map_err(|e| e.to_string())?;
                store
                    .get_note(&group.active_note_id)
                    .map_err(|e| e.to_string())
            }
        };
    }
    let store = state.store.lock().map_err(|e| e.to_string())?;
    store.get_note(id_or_label).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn set_note_dock(
    app: AppHandle,
    dock: State<'_, DockManager>,
    id: String,
    edge: Option<DockEdge>,
) -> Result<Note, String> {
    let label = resolve_window_label(&app, &id).unwrap_or_else(|| id.clone());
    dock.set_dock_edge(&app, &label, edge)?;
    let _ = emit_window_tabs_changed(&app, &label);
    let note = resolve_note_for_id_or_label(&app, &id)?;
    tray::emit_tray_refresh(&app);
    Ok(note)
}

#[tauri::command]
pub async fn toggle_note_dock(
    app: AppHandle,
    dock: State<'_, DockManager>,
    id: String,
) -> Result<Note, String> {
    let label = resolve_window_label(&app, &id).unwrap_or_else(|| id.clone());
    dock.toggle_dock(&app, &label)?;
    let _ = emit_window_tabs_changed(&app, &label);
    let note = resolve_note_for_id_or_label(&app, &id)?;
    tray::emit_tray_refresh(&app);
    Ok(note)
}

#[tauri::command]
pub async fn toggle_dock_auto_hide_pause(
    app: AppHandle,
    dock: State<'_, DockManager>,
    id: String,
) -> Result<DockStatePayload, String> {
    let label = resolve_window_label(&app, &id).unwrap_or(id);
    Ok(dock.toggle_auto_hide_paused(&app, &label))
}

#[tauri::command]
pub async fn hide_docked_note(
    app: AppHandle,
    dock: State<'_, DockManager>,
    id: String,
) -> Result<(), String> {
    let label = resolve_window_label(&app, &id).unwrap_or(id);
    dock.hide_docked_now(&app, &label);
    Ok(())
}

#[tauri::command]
pub async fn notify_note_activity(
    app: AppHandle,
    dock: State<'_, DockManager>,
    id: String,
    typing: bool,
    hold_open: Option<bool>,
    selection_hold: Option<bool>,
) -> Result<(), String> {
    let label = resolve_window_label(&app, &id).unwrap_or(id);
    dock.notify_activity(&label, typing, hold_open, selection_hold);
    Ok(())
}

#[tauri::command]
pub async fn get_dock_state(
    app: AppHandle,
    dock: State<'_, DockManager>,
    id: String,
) -> Result<DockStatePayload, String> {
    let label = resolve_window_label(&app, &id).unwrap_or(id);
    Ok(dock.get_dock_state(&label))
}

// ============================================================================
// Multi-Tab Window IPC Commands
// ============================================================================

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

    if let WindowHost::Group(group_id) = host {
        let state = app.state::<AppState>();
        let store = state.store.lock().map_err(|e| e.to_string())?;
        let updated = store
            .activate_group_tab_with_slots(&group_id, &note_id, visible_slots)
            .map_err(|e| e.to_string())?;
        registry.set_group_members(&updated.id, updated.note_ids);
        watcher::mark_internal_write(&app);
    }

    emit_window_tabs_changed(&app, &label)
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

fn hide_window_notes_blocking(app: &AppHandle, window_label: &str) -> Result<(), String> {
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

#[tauri::command]
pub async fn open_external_url(url: String) -> Result<(), String> {
    platform::open_external_url(&url)
}

#[tauri::command]
pub async fn get_update_status(
    manager: State<'_, UpdaterManager>,
) -> Result<UpdateStatusPayload, String> {
    Ok(manager.get_status())
}

#[tauri::command]
pub async fn check_for_updates(
    app: AppHandle,
    manager: State<'_, UpdaterManager>,
) -> Result<UpdateStatusPayload, String> {
    Ok(manager
        .check_for_updates(&app, updater::CheckTrigger::Manual)
        .await)
}

#[tauri::command]
pub async fn download_available_update(
    app: AppHandle,
    manager: State<'_, UpdaterManager>,
) -> Result<(), String> {
    manager.download_available_update(&app).await
}

#[tauri::command]
pub async fn install_ready_update(
    app: AppHandle,
    manager: State<'_, UpdaterManager>,
) -> Result<(), String> {
    manager.install_ready_update(&app).await
}

#[tauri::command]
pub async fn install_available_update(
    app: AppHandle,
    manager: State<'_, UpdaterManager>,
) -> Result<(), String> {
    manager.install_available_update(&app).await
}

#[tauri::command]
pub async fn skip_update_version(
    app: AppHandle,
    window: WebviewWindow,
    manager: State<'_, SettingsManager>,
    version: Option<String>,
) -> Result<SettingsSnapshot, String> {
    if !is_privileged_window_label(window.label())
        && window.label() != updater::UPDATER_WINDOW_LABEL
    {
        return Err(crate::i18n::pick(
            "当前窗口无权修改更新偏好",
            "This window is not authorized to change update preferences",
        )
        .to_string());
    }
    manager.set_skipped_update_version(&app, version)
}

#[tauri::command]
pub async fn open_updater_window(app: AppHandle) -> Result<(), String> {
    let app_handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || updater::open_updater_window(&app_handle))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn close_updater_window(app: AppHandle) -> Result<(), String> {
    updater::close_updater_window(&app);
    Ok(())
}

#[tauri::command]
pub async fn open_store_page() -> Result<(), String> {
    crate::platform::open_microsoft_store_page()
}

#[tauri::command]
pub async fn get_settings(
    app: AppHandle,
    manager: State<'_, SettingsManager>,
) -> Result<SettingsSnapshot, String> {
    Ok(manager.snapshot(&app))
}

#[tauri::command]
pub async fn set_auto_check_updates(
    app: AppHandle,
    window: WebviewWindow,
    manager: State<'_, SettingsManager>,
    enabled: bool,
) -> Result<SettingsSnapshot, String> {
    ensure_privileged_window(&window)?;
    manager.set_auto_check_updates(&app, enabled)
}

#[tauri::command]
pub async fn set_auto_download_updates(
    app: AppHandle,
    window: WebviewWindow,
    manager: State<'_, SettingsManager>,
    enabled: bool,
) -> Result<SettingsSnapshot, String> {
    ensure_privileged_window(&window)?;
    manager.set_auto_download_updates(&app, enabled)
}

#[tauri::command]
pub async fn pick_notes_directory(
    app: AppHandle,
    window: WebviewWindow,
) -> Result<Option<String>, String> {
    ensure_privileged_window(&window)?;
    let app_handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let picked = app_handle.dialog().file().blocking_pick_folder();
        match picked {
            None => Ok(None),
            Some(file_path) => {
                let path = file_path.into_path().map_err(|e| e.to_string())?;
                Ok(Some(path.to_string_lossy().to_string()))
            }
        }
    })
    .await
    .map_err(|e| e.to_string())?
}

fn switch_notes_directory(
    app: &AppHandle,
    target: PathBuf,
    setting_value: Option<String>,
    mode: DirectorySwitchMode,
) -> Result<SettingsSnapshot, String> {
    let manager = app.state::<SettingsManager>();
    if manager.env_override_dir().is_some() {
        if let Some(sync) = app.try_state::<crate::sync::SyncManager>() {
            sync.finish_directory_switch(app, false);
        }
        return Err(crate::i18n::pick(
            "当前受环境变量 DAYNOTE_DIR 覆盖，请取消环境变量后再切换存储目录",
            "The notes folder is currently overridden by the DAYNOTE_DIR environment variable. Unset it before switching folders.",
        )
        .to_string());
    }

    // Flush and fully close old windows BEFORE migrating files or swapping store so
    // no unsaved editor buffer is lost or written into the new directory's store.
    crate::windows::close_all_note_windows_and_wait(app, std::time::Duration::from_millis(1800));

    let new_store = {
        let state = app.state::<AppState>();
        let store = match state.store.lock() {
            Ok(s) => s,
            Err(e) => {
                if let Some(sync) = app.try_state::<crate::sync::SyncManager>() {
                    sync.finish_directory_switch(app, false);
                }
                return Err(e.to_string());
            }
        };
        match store.migrate_to_dir(target, mode) {
            Ok(s) => s,
            Err(e) => {
                if let Some(sync) = app.try_state::<crate::sync::SyncManager>() {
                    sync.finish_directory_switch(app, false);
                }
                let _ = restore_visible_windows(app);
                return Err(e.to_string());
            }
        }
    };
    let new_dir = new_store.notes_dir().to_path_buf();

    {
        let state = app.state::<AppState>();
        let mut store = match state.store.lock() {
            Ok(s) => s,
            Err(e) => {
                if let Some(sync) = app.try_state::<crate::sync::SyncManager>() {
                    sync.finish_directory_switch(app, false);
                }
                return Err(e.to_string());
            }
        };
        *store = new_store;
    }

    let persisted_setting = setting_value.map(|_| new_dir.to_string_lossy().to_string());
    if let Err(e) = manager.set_notes_dir_setting(persisted_setting) {
        if let Some(sync) = app.try_state::<crate::sync::SyncManager>() {
            sync.finish_directory_switch(app, true);
        }
        return Err(e);
    }

    if let Some(watcher) = app.try_state::<NotesWatcher>() {
        watcher.rewatch(new_dir);
        watcher.mark_internal_write();
    }

    {
        let state = app.state::<AppState>();
        let store = state.store.lock().map_err(|e| {
            if let Some(sync) = app.try_state::<crate::sync::SyncManager>() {
                sync.finish_directory_switch(app, true);
            }
            e.to_string()
        })?;
        if let Err(e) = store.ensure_welcome_note_with_locale(crate::i18n::is_en()) {
            if let Some(sync) = app.try_state::<crate::sync::SyncManager>() {
                sync.finish_directory_switch(app, true);
            }
            return Err(e.to_string());
        }
    }
    if let Err(e) = restore_visible_windows(app) {
        if let Some(sync) = app.try_state::<crate::sync::SyncManager>() {
            sync.finish_directory_switch(app, true);
        }
        return Err(e);
    }
    watcher::mark_internal_write(app);

    let snapshot = manager.snapshot(app);
    let _ = app.emit(SETTINGS_CHANGED_EVENT, &snapshot);
    tray::emit_tray_refresh(app);
    if let Some(sync) = app.try_state::<crate::sync::SyncManager>() {
        sync.finish_directory_switch(app, true);
    }
    Ok(snapshot)
}

#[tauri::command]
pub async fn change_notes_directory(
    app: AppHandle,
    window: WebviewWindow,
    target_dir: String,
    mode: DirectorySwitchMode,
) -> Result<SettingsSnapshot, String> {
    ensure_privileged_window(&window)?;
    let trimmed = target_dir.trim().to_string();
    if trimmed.is_empty() {
        return Err(crate::i18n::pick("目标目录不能为空", "Target folder cannot be empty").to_string());
    }
    if app.state::<SettingsManager>().env_override_dir().is_some() {
        return Err(crate::i18n::pick(
            "当前受环境变量 DAYNOTE_DIR 覆盖，请取消环境变量后再切换存储目录",
            "The notes folder is currently overridden by the DAYNOTE_DIR environment variable. Unset it before switching folders.",
        )
        .to_string());
    }
    let target_path = PathBuf::from(&trimmed);
    if let Some(sync) = app.try_state::<crate::sync::SyncManager>() {
        sync.prepare_directory_switch_async(&app, &target_path)
            .await?;
    }
    let app_handle = app.clone();
    match tauri::async_runtime::spawn_blocking(move || {
        switch_notes_directory(&app_handle, target_path, Some(trimmed), mode)
    })
    .await
    {
        Ok(res) => res,
        Err(e) => {
            if let Some(sync) = app.try_state::<crate::sync::SyncManager>() {
                sync.finish_directory_switch(&app, false);
            }
            Err(e.to_string())
        }
    }
}

#[tauri::command]
pub async fn reset_notes_directory(
    app: AppHandle,
    window: WebviewWindow,
    mode: DirectorySwitchMode,
) -> Result<SettingsSnapshot, String> {
    ensure_privileged_window(&window)?;
    if app.state::<SettingsManager>().env_override_dir().is_some() {
        return Err(crate::i18n::pick(
            "当前受环境变量 DAYNOTE_DIR 覆盖，请取消环境变量后再切换存储目录",
            "The notes folder is currently overridden by the DAYNOTE_DIR environment variable. Unset it before switching folders.",
        )
        .to_string());
    }
    let default_dir = app
        .state::<SettingsManager>()
        .default_notes_dir()
        .to_path_buf();
    if let Some(sync) = app.try_state::<crate::sync::SyncManager>() {
        sync.prepare_directory_switch_async(&app, &default_dir)
            .await?;
    }
    let app_handle = app.clone();
    match tauri::async_runtime::spawn_blocking(move || {
        switch_notes_directory(&app_handle, default_dir, None, mode)
    })
    .await
    {
        Ok(res) => res,
        Err(e) => {
            if let Some(sync) = app.try_state::<crate::sync::SyncManager>() {
                sync.finish_directory_switch(&app, false);
            }
            Err(e.to_string())
        }
    }
}

#[tauri::command]
pub async fn open_notes_directory(app: AppHandle) -> Result<(), String> {
    let path = {
        let state = app.state::<AppState>();
        let store = state.store.lock().map_err(|e| e.to_string())?;
        store.notes_dir().to_path_buf()
    };
    platform::open_path(&path)
}

#[tauri::command]
pub async fn get_unreadable_files(
    app: AppHandle,
) -> Result<Vec<daynote_core::UnreadableFile>, String> {
    let state = app.state::<AppState>();
    let store = state.store.lock().map_err(|e| e.to_string())?;
    Ok(store.unreadable_files())
}

#[tauri::command]
pub async fn set_autostart_enabled(
    app: AppHandle,
    window: WebviewWindow,
    manager: State<'_, SettingsManager>,
    enabled: bool,
) -> Result<SettingsSnapshot, String> {
    ensure_privileged_window(&window)?;
    manager.set_autostart_enabled(&app, enabled)?;
    let snapshot = manager.snapshot(&app);
    let _ = app.emit(SETTINGS_CHANGED_EVENT, &snapshot);
    Ok(snapshot)
}

#[tauri::command]
pub async fn open_system_startup_settings() -> Result<(), String> {
    platform::open_system_startup_settings()
}

#[tauri::command]
pub async fn get_markdown_file_assoc_status() -> Result<platform::MarkdownFileAssocStatus, String> {
    Ok(platform::get_markdown_file_assoc_status())
}

#[tauri::command]
pub async fn set_default_markdown_handler(
    window: WebviewWindow,
) -> Result<platform::SetDefaultMarkdownResult, String> {
    ensure_privileged_window(&window)?;
    platform::set_default_markdown_handler()
}

#[tauri::command]
pub async fn open_system_default_apps_settings() -> Result<(), String> {
    let _ = platform::register_markdown_file_association();
    platform::open_system_default_apps_settings()
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrashAssetsResult {
    pub deleted_count: usize,
    pub freed_bytes: u64,
    pub failed: Vec<String>,
}

#[tauri::command]
pub async fn scan_unreferenced_assets(app: AppHandle) -> Result<UnreferencedAssetsScan, String> {
    let notes_dir = {
        let state = app.state::<AppState>();
        let store = state.store.lock().map_err(|e| e.to_string())?;
        store.notes_dir().to_path_buf()
    };
    tauri::async_runtime::spawn_blocking(move || {
        core_scan_unreferenced_assets(&notes_dir, DEFAULT_ASSET_CLEANUP_GRACE_PERIOD)
            .map_err(|e| crate::i18n::format_core_error(&e))
    })
    .await
    .map_err(|e| e.to_string())?
}

fn filter_live_unreferenced_targets(
    notes_dir: &std::path::Path,
    rel_paths: Vec<String>,
) -> Result<Vec<String>, String> {
    let live_scan = core_scan_unreferenced_assets(notes_dir, std::time::Duration::ZERO)
        .map_err(|e| crate::i18n::format_core_error(&e))?;
    let live_unreferenced: std::collections::HashSet<String> = live_scan
        .items
        .into_iter()
        .map(|item| item.rel_path.trim().replace('\\', "/").to_ascii_lowercase())
        .collect();
    let mut seen = std::collections::HashSet::new();
    Ok(rel_paths
        .into_iter()
        .filter(|rel| {
            let normalized = rel
                .trim()
                .replace('\\', "/")
                .trim_start_matches("./")
                .to_ascii_lowercase();
            live_unreferenced.contains(&normalized) && seen.insert(normalized)
        })
        .collect())
}

#[tauri::command]
pub async fn trash_unreferenced_assets(
    app: AppHandle,
    window: WebviewWindow,
    rel_paths: Vec<String>,
) -> Result<TrashAssetsResult, String> {
    ensure_privileged_window(&window)?;
    let notes_dir = {
        let state = app.state::<AppState>();
        let store = state.store.lock().map_err(|e| e.to_string())?;
        store.notes_dir().to_path_buf()
    };
    let app_handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        // Re-scan live unreferenced assets right before trashing and only move the
        // intersection (user_selected ∩ live_unreferenced) so recently re-referenced images
        // are never deleted.
        let safe_targets = filter_live_unreferenced_targets(&notes_dir, rel_paths)?;
        let mut deleted_count = 0usize;
        let mut freed_bytes = 0u64;
        let mut failed = Vec::new();
        let mut removed_keys = std::collections::HashSet::new();

        for rel_path in safe_targets {
            let abs_path = match resolve_cleanup_asset_path(&notes_dir, &rel_path) {
                Ok(p) => p,
                Err(_) => {
                    failed.push(rel_path);
                    continue;
                }
            };
            let size = std::fs::metadata(&abs_path).map(|m| m.len()).unwrap_or(0);
            match trash::delete(&abs_path) {
                Ok(()) => {
                    deleted_count += 1;
                    freed_bytes = freed_bytes.saturating_add(size);
                    let normalized = rel_path.trim().replace('\\', "/");
                    removed_keys.insert(normalized.to_ascii_lowercase());
                }
                Err(_) => {
                    failed.push(rel_path);
                }
            }
        }

        if deleted_count > 0 {
            watcher::mark_internal_write(&app_handle);
            if let Ok(Some(mut sync_state)) = crate::sync::state::SyncStateFile::load(&notes_dir) {
                let before = sync_state.assets.len();
                sync_state
                    .assets
                    .retain(|key, _| !removed_keys.contains(&key.to_ascii_lowercase()));
                if sync_state.assets.len() != before {
                    let _ = sync_state.save(&notes_dir);
                }
            }
        }

        Ok(TrashAssetsResult {
            deleted_count,
            freed_bytes,
            failed,
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn reveal_asset_in_folder(
    state: State<'_, AppState>,
    rel_path: String,
) -> Result<(), String> {
    let notes_dir = {
        let store = state.store.lock().map_err(|e| e.to_string())?;
        store.notes_dir().to_path_buf()
    };
    let abs_path = resolve_cleanup_asset_path(&notes_dir, &rel_path)
        .map_err(|e| crate::i18n::format_core_error(&e))?;
    platform::reveal_file_in_folder(&abs_path)
}

#[tauri::command]
pub async fn check_shortcut_availability(
    app: AppHandle,
    manager: State<'_, SettingsManager>,
    action: ShortcutAction,
    shortcut: String,
) -> Result<ShortcutCheckResult, String> {
    Ok(manager.check_shortcut_availability(&app, action, &shortcut))
}

#[tauri::command]
pub async fn update_shortcuts(
    app: AppHandle,
    window: WebviewWindow,
    manager: State<'_, SettingsManager>,
    shortcuts: ShortcutConfig,
) -> Result<SettingsSnapshot, String> {
    ensure_privileged_window(&window)?;
    manager.update_shortcuts(&app, shortcuts)
}

#[tauri::command]
pub async fn update_dock_hide_mode(
    app: AppHandle,
    window: WebviewWindow,
    manager: State<'_, SettingsManager>,
    mode: DockHideMode,
) -> Result<SettingsSnapshot, String> {
    ensure_privileged_window(&window)?;
    manager.update_dock_hide_mode(&app, mode)
}

#[tauri::command]
pub async fn update_dock_strip_width(
    app: AppHandle,
    window: WebviewWindow,
    manager: State<'_, SettingsManager>,
    width: u32,
) -> Result<SettingsSnapshot, String> {
    ensure_privileged_window(&window)?;
    manager.update_dock_strip_width(&app, width)
}

#[tauri::command]
pub async fn update_dock_peek_width(
    app: AppHandle,
    window: WebviewWindow,
    manager: State<'_, SettingsManager>,
    width: u32,
) -> Result<SettingsSnapshot, String> {
    ensure_privileged_window(&window)?;
    manager.update_dock_peek_width(&app, width)
}

#[tauri::command]
pub async fn update_dock_handle_length(
    app: AppHandle,
    window: WebviewWindow,
    manager: State<'_, SettingsManager>,
    length: u32,
) -> Result<SettingsSnapshot, String> {
    ensure_privileged_window(&window)?;
    manager.update_dock_handle_length(&app, length)
}

#[tauri::command]
pub async fn update_default_note_color(
    app: AppHandle,
    window: WebviewWindow,
    manager: State<'_, SettingsManager>,
    color: NoteColor,
) -> Result<SettingsSnapshot, String> {
    ensure_privileged_window(&window)?;
    manager.update_default_note_color(&app, color)
}

#[tauri::command]
pub async fn update_new_note_mode(
    app: AppHandle,
    window: WebviewWindow,
    manager: State<'_, SettingsManager>,
    mode: NewNoteMode,
) -> Result<SettingsSnapshot, String> {
    ensure_privileged_window(&window)?;
    manager.update_new_note_mode(&app, mode)
}

#[tauri::command]
pub async fn update_document_content_width(
    app: AppHandle,
    window: WebviewWindow,
    manager: State<'_, SettingsManager>,
    width: u32,
) -> Result<SettingsSnapshot, String> {
    if !is_privileged_window_label(window.label()) && !window.label().starts_with("doc-") {
        return Err(crate::i18n::pick(
            "当前窗口无权修改文档排版宽度",
            "This window is not authorized to change document content width",
        )
        .to_string());
    }
    manager.update_document_content_width(&app, width)
}

#[tauri::command]
pub async fn update_note_font_size(
    app: AppHandle,
    window: WebviewWindow,
    manager: State<'_, SettingsManager>,
    size: u32,
) -> Result<SettingsSnapshot, String> {
    if !is_privileged_window_label(window.label()) && !window.label().starts_with("note-") {
        return Err(crate::i18n::pick(
            "当前窗口无权修改便签字体大小",
            "This window is not authorized to change note font size",
        )
        .to_string());
    }
    manager.update_note_font_size(&app, size)
}

#[tauri::command]
pub async fn update_document_font_size(
    app: AppHandle,
    window: WebviewWindow,
    manager: State<'_, SettingsManager>,
    size: u32,
) -> Result<SettingsSnapshot, String> {
    if !is_privileged_window_label(window.label()) && !window.label().starts_with("doc-") {
        return Err(crate::i18n::pick(
            "当前窗口无权修改文档字体大小",
            "This window is not authorized to change document font size",
        )
        .to_string());
    }
    manager.update_document_font_size(&app, size)
}

#[tauri::command]
pub async fn set_app_language(
    app: AppHandle,
    window: WebviewWindow,
    manager: State<'_, SettingsManager>,
    language: crate::i18n::AppLanguage,
) -> Result<SettingsSnapshot, String> {
    ensure_privileged_window(&window)?;
    manager.update_language(&app, language)
}

#[tauri::command]
pub async fn open_settings_window(app: AppHandle) -> Result<(), String> {
    tray::hide_tray_menu_and_wait(&app).await;
    let app_handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || settings::open_settings_window(&app_handle))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn close_settings_window(app: AppHandle) -> Result<(), String> {
    settings::close_settings_window(&app);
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

#[tauri::command]
pub async fn tray_open_cheatsheet(app: AppHandle) -> Result<(), String> {
    tray::hide_tray_menu_and_wait(&app).await;
    let app_handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        cheatsheet::open_cheatsheet_window_blocking(&app_handle)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn get_tray_snapshot(app: AppHandle) -> Result<tray::TraySnapshot, String> {
    Ok(tray::build_tray_snapshot(&app))
}

#[tauri::command]
pub async fn tray_create_note(app: AppHandle) -> Result<(), String> {
    tray::hide_tray_menu_and_wait(&app).await;
    let app_handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || create_note_and_open(&app_handle, None))
        .await
        .map_err(|e| e.to_string())??;
    Ok(())
}

#[tauri::command]
pub async fn tray_show_all_notes(app: AppHandle) -> Result<(), String> {
    tray::hide_tray_menu_and_wait(&app).await;
    let app_handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || tray::show_all_notes_blocking(&app_handle))
        .await
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub async fn tray_hide_all_notes(app: AppHandle) -> Result<(), String> {
    tray::hide_tray_menu(&app);
    let app_handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || tray::hide_all_notes_blocking(&app_handle))
        .await
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub async fn tray_restore_note(app: AppHandle, id: String) -> Result<(), String> {
    tray::hide_tray_menu_and_wait(&app).await;
    let app_handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || tray::restore_note_blocking(&app_handle, &id))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn tray_check_updates(app: AppHandle) -> Result<(), String> {
    tray::hide_tray_menu_and_wait(&app).await;
    let app_handle = app.clone();
    tauri::async_runtime::spawn(async move {
        let window_app = app_handle.clone();
        let _ = tauri::async_runtime::spawn_blocking(move || {
            updater::open_updater_window(&window_app)
        })
        .await;
        let manager = app_handle.state::<UpdaterManager>();
        let current = manager.get_status();
        let keep_existing = matches!(
            current,
            UpdateStatusPayload::Downloading { .. }
                | UpdateStatusPayload::ReadyToInstall { .. }
                | UpdateStatusPayload::Installing { .. }
        ) || (matches!(current, UpdateStatusPayload::Available { .. })
            && manager.has_available_update(&app_handle));
        if !keep_existing {
            let _ = manager
                .check_for_updates(&app_handle, updater::CheckTrigger::Manual)
                .await;
        }
    });
    Ok(())
}

#[tauri::command]
pub async fn tray_quit_app(app: AppHandle) -> Result<(), String> {
    tray::hide_tray_menu(&app);
    crate::note_popup::hide_note_popup(&app);
    if let Some(sync) = app.try_state::<crate::sync::SyncManager>() {
        if !sync.begin_exit() {
            return Ok(());
        }
        // Provide immediate visual exit feedback while keeping WebViews alive briefly so
        // `APP_FLUSH_BEFORE_EXIT_EVENT` can flush dirty buffers before `app.exit(0)`.
        tray::remove_tray_icon(&app);
        platform::clear_all_dock_handles(&app);
        let hide_app = app.clone();
        let _ = app.run_on_main_thread(move || {
            for win in hide_app.webview_windows().values() {
                platform::hide_window(win);
            }
        });
        let _ = app.emit(crate::sync::APP_FLUSH_BEFORE_EXIT_EVENT, ());
        let app_handle = app.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(150)).await;
            let sync = app_handle.state::<crate::sync::SyncManager>();
            sync.flush_before_exit(&app_handle, std::time::Duration::from_secs(4))
                .await;
            app_handle.exit(0);
        });
        return Ok(());
    }
    tray::remove_tray_icon(&app);
    app.exit(0);
    Ok(())
}

#[tauri::command]
pub async fn hide_tray_menu(app: AppHandle) -> Result<(), String> {
    tray::hide_tray_menu(&app);
    Ok(())
}

#[tauri::command]
pub async fn tray_show_preview(
    app: AppHandle,
    note_id: String,
    anchor_offset_y: f64,
) -> Result<(), String> {
    let app_handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        tray::show_tray_preview_blocking(&app_handle, &note_id, anchor_offset_y)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn tray_hide_preview(app: AppHandle) -> Result<(), String> {
    tray::hide_tray_preview(&app);
    Ok(())
}

#[tauri::command]
pub async fn tray_get_latest_preview(
    state: State<'_, tray::TrayMenuState>,
) -> Result<Option<tray::TrayNoteSummary>, String> {
    Ok(state.latest_preview())
}

#[tauri::command]
pub async fn tray_focus_note(app: AppHandle, note_id: String) -> Result<(), String> {
    tray::hide_tray_menu_and_wait(&app).await;
    let app_handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || tray::focus_note_blocking(&app_handle, &note_id))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn tray_hide_note(app: AppHandle, note_id: String) -> Result<(), String> {
    let app_handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        tray::hide_note_from_tray_blocking(&app_handle, &note_id)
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

fn notify_sync_local_content_change(app: &AppHandle) {
    if let Some(sync) = app.try_state::<crate::sync::SyncManager>() {
        sync.notify_local_content_change();
    }
}

fn notify_sync_local_urgent_change(app: &AppHandle) {
    if let Some(sync) = app.try_state::<crate::sync::SyncManager>() {
        sync.notify_local_urgent_change();
    }
}

#[tauri::command]
pub async fn flush_cloud_sync_now(
    sync: State<'_, crate::sync::SyncManager>,
) -> Result<(), String> {
    sync.flush_sync_now();
    Ok(())
}

#[tauri::command]
pub async fn ack_window_close_flush(
    window: WebviewWindow,
    token: u64,
) -> Result<(), String> {
    crate::windows::ack_window_close_flush(window.label(), token);
    Ok(())
}

#[tauri::command]
pub async fn confirm_window_close(
    app: AppHandle,
    window: WebviewWindow,
    token: u64,
) -> Result<(), String> {
    crate::windows::confirm_window_close(&app, window.label(), token);
    Ok(())
}

#[tauri::command]
pub async fn set_note_editing_dirty(
    window: WebviewWindow,
    sync: State<'_, crate::sync::SyncManager>,
    note_id: String,
    dirty: bool,
) -> Result<(), String> {
    sync.set_note_editing_dirty(window.label(), note_id, dirty);
    Ok(())
}

#[tauri::command]
pub async fn open_settings_section(app: AppHandle, section: String) -> Result<(), String> {
    tray::hide_tray_menu_and_wait(&app).await;
    let app_handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        settings::open_settings_window_at(&app_handle, Some(section.as_str()))
    })
    .await
    .map_err(|e| e.to_string())??;
    Ok(())
}

#[tauri::command]
pub async fn get_sync_snapshot(
    app: AppHandle,
    sync: State<'_, crate::sync::SyncManager>,
) -> Result<crate::sync::SyncSnapshot, String> {
    Ok(sync.snapshot(&app))
}

#[tauri::command]
pub async fn set_cloud_region(
    app: AppHandle,
    sync: State<'_, crate::sync::SyncManager>,
    region: crate::sync::state::CloudRegion,
) -> Result<crate::sync::SyncSnapshot, String> {
    sync.set_region(&app, region)
}

#[tauri::command]
pub async fn start_cloud_login(
    app: AppHandle,
    sync: State<'_, crate::sync::SyncManager>,
) -> Result<crate::sync::SyncSnapshot, String> {
    sync.start_login(&app)
}

#[tauri::command]
pub async fn cancel_cloud_login(
    app: AppHandle,
    sync: State<'_, crate::sync::SyncManager>,
) -> Result<crate::sync::SyncSnapshot, String> {
    sync.cancel_login(&app)
}

#[tauri::command]
pub async fn logout_cloud(
    app: AppHandle,
    sync: State<'_, crate::sync::SyncManager>,
) -> Result<crate::sync::SyncSnapshot, String> {
    sync.logout(&app).await
}

#[tauri::command]
pub async fn set_cloud_sync_enabled(
    app: AppHandle,
    sync: State<'_, crate::sync::SyncManager>,
    enabled: bool,
) -> Result<crate::sync::SyncSnapshot, String> {
    sync.set_sync_enabled(&app, enabled)
}

#[tauri::command]
pub async fn sync_cloud_now(
    app: AppHandle,
    sync: State<'_, crate::sync::SyncManager>,
) -> Result<crate::sync::SyncSnapshot, String> {
    sync.sync_now(&app).await
}

#[tauri::command]
pub async fn dismiss_sync_preflight(
    app: AppHandle,
    sync: State<'_, crate::sync::SyncManager>,
) -> Result<crate::sync::SyncSnapshot, String> {
    sync.dismiss_preflight(&app)
}

#[tauri::command]
pub async fn dismiss_sync_conflicts(
    app: AppHandle,
    sync: State<'_, crate::sync::SyncManager>,
) -> Result<crate::sync::SyncSnapshot, String> {
    sync.dismiss_conflicts(&app)
}

#[tauri::command]
pub async fn dismiss_sync_warnings(
    app: AppHandle,
    sync: State<'_, crate::sync::SyncManager>,
) -> Result<crate::sync::SyncSnapshot, String> {
    sync.dismiss_warnings(&app)
}

#[tauri::command]
pub async fn dismiss_sync_alert(
    app: AppHandle,
    sync: State<'_, crate::sync::SyncManager>,
    alert_key: String,
) -> Result<crate::sync::SyncSnapshot, String> {
    sync.dismiss_sync_alert(&app, alert_key)
}

#[tauri::command]
pub async fn show_note_popup(
    app: AppHandle,
    window: WebviewWindow,
    request: crate::note_popup::ShowNotePopupRequest,
) -> Result<(), String> {
    let app_handle = app.clone();
    let owner_label = window.label().to_string();
    tauri::async_runtime::spawn_blocking(move || {
        crate::note_popup::show_note_popup_blocking(&app_handle, owner_label, request)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn hide_note_popup(app: AppHandle) -> Result<(), String> {
    crate::note_popup::hide_note_popup(&app);
    Ok(())
}

#[tauri::command]
pub async fn resize_note_popup(app: AppHandle, height: f64) -> Result<(), String> {
    crate::note_popup::resize_note_popup(&app, height);
    Ok(())
}

#[tauri::command]
pub async fn get_note_popup_state(
    manager: State<'_, crate::note_popup::NotePopupManager>,
) -> Result<Option<crate::note_popup::NotePopupStatePayload>, String> {
    Ok(manager.latest_payload())
}

#[tauri::command]
pub async fn emit_note_popup_action(
    app: AppHandle,
    owner_label: String,
    action: serde_json::Value,
) -> Result<(), String> {
    crate::note_popup::emit_action_to_owner(&app, &owner_label, action)
}

#[tauri::command]
pub async fn get_mcp_overview(
    sync: State<'_, crate::sync::SyncManager>,
) -> Result<crate::sync::McpOverviewResponse, String> {
    sync.get_mcp_overview().await
}

#[tauri::command]
pub async fn set_mcp_enabled(
    app: AppHandle,
    sync: State<'_, crate::sync::SyncManager>,
    enabled: bool,
) -> Result<crate::sync::SyncSnapshot, String> {
    sync.set_mcp_enabled(&app, enabled).await
}

#[tauri::command]
pub async fn dismiss_welcome_cloud_guide(
    app: AppHandle,
    settings: State<'_, crate::settings::SettingsManager>,
) -> Result<crate::settings::SettingsSnapshot, String> {
    settings.dismiss_welcome_cloud_guide(&app)
}

#[tauri::command]
pub async fn get_billing_catalog(
    sync: State<'_, crate::sync::SyncManager>,
    region: Option<crate::sync::state::CloudRegion>,
) -> Result<crate::sync::billing::BillingCatalogResponse, String> {
    sync.get_billing_catalog(region).await
}

#[tauri::command]
pub async fn get_billing_plans(
    app: AppHandle,
    sync: State<'_, crate::sync::SyncManager>,
) -> Result<crate::sync::billing::BillingPlansResponse, String> {
    sync.get_billing_plans(&app).await
}

#[tauri::command]
pub async fn create_nowpay_checkout(
    sync: State<'_, crate::sync::SyncManager>,
    sku_code: String,
    sku_id: Option<String>,
) -> Result<crate::sync::billing::NowPayCheckoutResponse, String> {
    sync.create_nowpay_checkout(sku_code, sku_id).await
}

#[tauri::command]
pub async fn consult_nowpay_entitlement(
    app: AppHandle,
    sync: State<'_, crate::sync::SyncManager>,
    out_order_no: Option<String>,
) -> Result<crate::sync::billing::NowPayConsultResponse, String> {
    sync.consult_nowpay_entitlement(&app, out_order_no).await
}

#[tauri::command]
pub async fn create_alipay_webpay_checkout(
    sync: State<'_, crate::sync::SyncManager>,
    sku_code: String,
    display_mode: Option<String>,
    qrcode_width: Option<u32>,
) -> Result<crate::sync::billing::AlipayWebPayCheckoutResponse, String> {
    sync.create_alipay_webpay_checkout(sku_code, display_mode, qrcode_width)
        .await
}

#[tauri::command]
pub async fn query_alipay_webpay_order_status(
    app: AppHandle,
    sync: State<'_, crate::sync::SyncManager>,
    out_order_no: String,
) -> Result<crate::sync::billing::AlipayWebPayOrderStatusResponse, String> {
    sync.query_alipay_webpay_order_status(&app, out_order_no)
        .await
}

#[tauri::command]
pub async fn close_alipay_webpay_order(
    sync: State<'_, crate::sync::SyncManager>,
    out_order_no: String,
) -> Result<crate::sync::billing::AlipayWebPayCloseResponse, String> {
    sync.close_alipay_webpay_order(out_order_no).await
}

#[tauri::command]
pub async fn create_creem_checkout(
    sync: State<'_, crate::sync::SyncManager>,
    plan_code: String,
) -> Result<crate::sync::billing::CreemCheckoutResponse, String> {
    sync.create_creem_checkout(plan_code).await
}

#[tauri::command]
pub async fn create_creem_portal(
    sync: State<'_, crate::sync::SyncManager>,
) -> Result<crate::sync::billing::CreemPortalResponse, String> {
    sync.create_creem_portal().await
}

#[tauri::command]
pub async fn redeem_code(
    app: AppHandle,
    sync: State<'_, crate::sync::SyncManager>,
    code: String,
) -> Result<crate::sync::billing::RedeemCodeResponse, String> {
    sync.redeem_code(&app, code).await
}

#[tauri::command]
pub async fn get_document_state(
    app: AppHandle,
    window_label: String,
) -> Result<crate::document::DocumentSnapshot, String> {
    crate::document::get_document_state(&app, &window_label)
}

#[tauri::command]
pub async fn save_document_file(
    app: AppHandle,
    window_label: String,
    content: String,
) -> Result<crate::document::DocumentSaveResult, String> {
    crate::document::save_document_file(&app, &window_label, content)
}

#[tauri::command]
pub async fn reload_document_file(
    app: AppHandle,
    window_label: String,
) -> Result<crate::document::DocumentSnapshot, String> {
    crate::document::reload_document_file(&app, &window_label)
}

#[tauri::command]
pub async fn read_document_image(
    app: AppHandle,
    window_label: String,
    raw_src: String,
) -> Result<String, String> {
    let app_handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        crate::document::read_document_image(&app_handle, &window_label, raw_src)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn save_document_pasted_image(
    app: AppHandle,
    window_label: String,
    mime_type: String,
    bytes: Vec<u8>,
) -> Result<crate::document::DocumentSaveImageResult, String> {
    let app_handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        crate::document::save_document_pasted_image(&app_handle, &window_label, &mime_type, &bytes)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn open_document_file(app: AppHandle, path: String) -> Result<String, String> {
    let app_handle = app.clone();
    let target = PathBuf::from(path.trim());
    tauri::async_runtime::spawn_blocking(move || {
        crate::document::open_document_window(&app_handle, target)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn reveal_document_in_folder(
    app: AppHandle,
    window_label: String,
) -> Result<(), String> {
    crate::document::reveal_document_in_folder(&app, &window_label)
}

#[tauri::command]
pub async fn reveal_document_window(
    app: AppHandle,
    window: WebviewWindow,
) -> Result<(), String> {
    crate::document::reveal_document_window(&app, &window)
}

#[tauri::command]
pub async fn force_close_document_window(
    app: AppHandle,
    window: WebviewWindow,
) -> Result<(), String> {
    crate::document::force_close_document_window(&app, &window)
}

#[tauri::command]
pub async fn report_frontend_error(
    app: AppHandle,
    source: String,
    message: String,
    stack: Option<String>,
) -> Result<(), String> {
    let config_dir = app
        .try_state::<crate::recovery::RecoveryState>()
        .map(|s| s.config_dir().to_path_buf())
        .or_else(|| {
            app.try_state::<SettingsManager>()
                .map(|m| m.config_dir())
        })
        .unwrap_or_else(crate::recovery::resolve_early_config_dir);
    crate::recovery::append_frontend_crash_log(
        &config_dir,
        &source,
        &message,
        stack.as_deref(),
    )
}

#[tauri::command]
pub async fn get_recovery_state(
    state: State<'_, crate::recovery::RecoveryState>,
) -> Result<crate::recovery::RecoverySnapshot, String> {
    Ok(state.snapshot())
}

#[tauri::command]
pub async fn recovery_open_notes_dir(
    window: WebviewWindow,
    state: State<'_, crate::recovery::RecoveryState>,
) -> Result<(), String> {
    ensure_recovery_window(&window)?;
    let notes_dir = state.notes_dir();
    if !notes_dir.exists() {
        return Err(crate::i18n::pick(
            "便签文件夹不存在",
            "Notes folder does not exist",
        )
        .to_string());
    }
    platform::open_path(notes_dir)
}

#[tauri::command]
pub async fn recovery_open_logs_dir(
    window: WebviewWindow,
    state: State<'_, crate::recovery::RecoveryState>,
) -> Result<(), String> {
    ensure_recovery_window(&window)?;
    let logs_dir = state.logs_dir();
    let _ = std::fs::create_dir_all(&logs_dir);
    platform::open_path(&logs_dir)
}

#[tauri::command]
pub async fn recovery_reset_layout(
    window: WebviewWindow,
    state: State<'_, crate::recovery::RecoveryState>,
) -> Result<Option<String>, String> {
    ensure_recovery_window(&window)?;
    crate::recovery::reset_layout(state.notes_dir())
}

#[tauri::command]
pub async fn recovery_reset_settings(
    window: WebviewWindow,
    state: State<'_, crate::recovery::RecoveryState>,
) -> Result<Option<String>, String> {
    ensure_recovery_window(&window)?;
    crate::recovery::reset_settings(state.config_dir())
}

#[tauri::command]
pub async fn recovery_relaunch_normal(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, crate::recovery::RecoveryState>,
) -> Result<(), String> {
    ensure_recovery_window(&window)?;
    crate::recovery::mark_clean_exit(state.config_dir(), state.current_version());

    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    if !cfg!(debug_assertions) {
        tauri_plugin_single_instance::destroy(&app);
    }

    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    std::process::Command::new(exe)
        .spawn()
        .map_err(|e| e.to_string())?;
    app.exit(0);
    Ok(())
}

#[tauri::command]
pub async fn recovery_quit_app(
    app: AppHandle,
    window: WebviewWindow,
) -> Result<(), String> {
    ensure_recovery_window(&window)?;
    app.exit(0);
    Ok(())
}
