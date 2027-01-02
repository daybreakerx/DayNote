use daynote_core::{DockEdge, Note};
use tauri::{AppHandle, Emitter, Manager, State, WebviewWindow};

use crate::cheatsheet;
use crate::dock::{read_window_and_work_area, DockManager, DockStatePayload, RectPx};
use crate::platform;
use crate::tray;
use crate::updater::{self, UpdateStatusPayload, UpdaterManager};
use crate::utility_reveal;
use crate::windows::{
    emit_window_tabs_changed, resolve_window_label, reveal_window_once, WindowHost, WindowRegistry,
};

use super::note::create_note_and_open;
use super::AppState;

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

#[tauri::command]
pub async fn ack_window_close_flush(window: WebviewWindow, token: u64) -> Result<(), String> {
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

    let (work_rect, scale) =
        if let Some((_win_rect, work, work_scale)) = read_window_and_work_area(&window) {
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

#[tauri::command]
pub async fn open_external_url(url: String) -> Result<(), String> {
    platform::open_external_url(&url)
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
            let sync_flush = async {
                let sync = app_handle.state::<crate::sync::SyncManager>();
                sync.flush_before_exit(&app_handle, std::time::Duration::from_secs(4))
                    .await;
            };
            let telemetry_flush = async {
                if let Some(telemetry) =
                    app_handle.try_state::<crate::telemetry::TelemetryManager>()
                {
                    telemetry
                        .flush_before_exit(std::time::Duration::from_millis(800))
                        .await;
                }
            };
            tokio::join!(sync_flush, telemetry_flush);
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
