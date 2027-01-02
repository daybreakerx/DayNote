use std::time::Duration;

use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::window::Color;
use tauri::{
    AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, Rect, WebviewUrl, WindowEvent,
};

use crate::commands::AppState;
use crate::dock::{read_window_and_work_area, RectPx};
use crate::platform;
use crate::settings::SettingsManager;
use crate::updater::UpdaterManager;
use crate::windows::webview_window_builder;

use super::actions::show_all_notes;
use super::layout::{
    build_preview, compute_tray_menu_height, compute_tray_menu_position_with_pad,
    compute_tray_preview_position_with_pad, resolve_tray_note_status,
};
use super::state::{
    tray_window_build_lock, HiddenNoteSummary, TrayMenuState, TrayNoteSummary, TraySnapshot,
};
use super::{
    TRAY_MENU_BASE_HEIGHT, TRAY_MENU_LABEL, TRAY_MENU_WIDTH, TRAY_PREVIEW_EVENT,
    TRAY_PREVIEW_HEIGHT, TRAY_PREVIEW_LABEL, TRAY_PREVIEW_WIDTH, TRAY_REFRESH_EVENT,
};

const TRAY_BLUR_DEBOUNCE_MS: u64 = 80;
const TRAY_HIDE_WAIT_TIMEOUT_MS: u64 = 500;

pub fn build_tray_snapshot(app: &AppHandle) -> TraySnapshot {
    let raw_notes = app
        .try_state::<AppState>()
        .and_then(|state| {
            state.store.lock().ok().and_then(|store| {
                let notes = store.list_notes().ok()?;
                let unreadable_ids = store.unreadable_note_ids();
                Some(
                    notes
                        .into_iter()
                        .filter(|note| !unreadable_ids.contains(&note.meta.id))
                        .collect::<Vec<_>>(),
                )
            })
        })
        .unwrap_or_default();
    let shortcuts = app
        .try_state::<SettingsManager>()
        .map(|manager| manager.shortcuts())
        .unwrap_or_default();
    let (has_update, update_ready) = app
        .try_state::<UpdaterManager>()
        .map(|manager| (manager.has_available_update(app), manager.has_ready_update()))
        .unwrap_or((false, false));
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
        update_ready,
        notes,
        hidden_notes,
    }
}

pub fn emit_tray_refresh(app: &AppHandle) {
    if app.try_state::<AppState>().is_none() {
        return;
    }
    let snapshot = build_tray_snapshot(app);
    // Avoid resizing while the tray menu is already visible so hovering rows never jitters.
    if let Some(window) = app.get_webview_window(TRAY_MENU_LABEL) {
        if !window.is_visible().unwrap_or(false) {
            let pad = platform::popup_shadow_pad_logical();
            let height = compute_tray_menu_height(snapshot.notes.len());
            let _ = window.set_size(LogicalSize::new(
                TRAY_MENU_WIDTH + 2.0 * pad,
                height + 2.0 * pad,
            ));
        }
    }
    let _ = app.emit(TRAY_REFRESH_EVENT, &snapshot);
}

pub fn hide_tray_preview(app: &AppHandle) {
    if let Some(state) = app.try_state::<TrayMenuState>() {
        state.next_preview_gen();
        state.clear_latest_preview();
    }
    let app_handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        if let Some(window) = app_handle.get_webview_window(TRAY_PREVIEW_LABEL) {
            platform::hide_window(&window);
        }
    });
}

pub fn hide_tray_menu(app: &AppHandle) {
    if let Some(state) = app.try_state::<TrayMenuState>() {
        state.bump_session_gen();
        state.clear_latest_preview();
    }
    let app_handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        if let Some(preview) = app_handle.get_webview_window(TRAY_PREVIEW_LABEL) {
            platform::hide_window(&preview);
        }
        if let Some(menu) = app_handle.get_webview_window(TRAY_MENU_LABEL) {
            platform::hide_window(&menu);
        }
    });
}

/// Hides the tray menu and preview on the Win32/UI main thread and waits (with a bounded timeout)
/// for the hide to complete before a caller starts building a new WebView2 window.
pub async fn hide_tray_menu_and_wait(app: &AppHandle) {
    if let Some(state) = app.try_state::<TrayMenuState>() {
        state.bump_session_gen();
        state.clear_latest_preview();
    }
    let (tx, rx) = tokio::sync::oneshot::channel::<()>();
    let app_handle = app.clone();
    if app
        .run_on_main_thread(move || {
            if let Some(preview) = app_handle.get_webview_window(TRAY_PREVIEW_LABEL) {
                platform::hide_window(&preview);
            }
            if let Some(menu) = app_handle.get_webview_window(TRAY_MENU_LABEL) {
                platform::hide_window(&menu);
            }
            let _ = tx.send(());
        })
        .is_ok()
    {
        let _ = tokio::time::timeout(Duration::from_millis(TRAY_HIDE_WAIT_TIMEOUT_MS), rx).await;
    }
}

pub fn handle_tray_menu_blur(app: &AppHandle) {
    let blur_gen = app
        .try_state::<TrayMenuState>()
        .map(|state| state.next_blur_gen())
        .unwrap_or(0);
    let app_handle = app.clone();
    std::thread::spawn(move || {
        let menu_visible_now = app_handle
            .get_webview_window(TRAY_MENU_LABEL)
            .and_then(|w| w.is_visible().ok())
            .unwrap_or(false);
        if !menu_visible_now {
            hide_tray_preview(&app_handle);
            return;
        }
        std::thread::sleep(Duration::from_millis(TRAY_BLUR_DEBOUNCE_MS));
        let menu_visible = app_handle
            .get_webview_window(TRAY_MENU_LABEL)
            .and_then(|w| w.is_visible().ok())
            .unwrap_or(false);
        if !menu_visible {
            hide_tray_preview(&app_handle);
            return;
        }
        if let Some(state) = app_handle.try_state::<TrayMenuState>() {
            if !state.is_blur_gen_current(blur_gen) {
                return;
            }
            if let Some(remaining) = state.remaining_blur_grace() {
                std::thread::sleep(remaining + Duration::from_millis(20));
                if !state.is_blur_gen_current(blur_gen) {
                    return;
                }
                let still_visible = app_handle
                    .get_webview_window(TRAY_MENU_LABEL)
                    .and_then(|w| w.is_visible().ok())
                    .unwrap_or(false);
                if !still_visible {
                    hide_tray_preview(&app_handle);
                    return;
                }
            }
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

fn is_app_exiting(app: &AppHandle) -> bool {
    app.try_state::<crate::sync::SyncManager>()
        .is_some_and(|sync| sync.is_exiting())
}

pub fn ensure_tray_menu_window(app: &AppHandle) -> Result<(), String> {
    if is_app_exiting(app) || app.get_webview_window(TRAY_MENU_LABEL).is_some() {
        return Ok(());
    }
    let _build_guard = tray_window_build_lock()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if is_app_exiting(app) || app.get_webview_window(TRAY_MENU_LABEL).is_some() {
        return Ok(());
    }
    let win10_frame = platform::uses_css_rounded_frame();
    let pad = if win10_frame {
        platform::WIN10_POPUP_SHADOW_PAD
    } else {
        0.0
    };
    let url = if win10_frame {
        "index.html?view=tray&frame=win10"
    } else {
        "index.html?view=tray"
    };
    let mut builder = webview_window_builder(app, TRAY_MENU_LABEL, WebviewUrl::App(url.into()))
        .title("DayNote")
        .inner_size(TRAY_MENU_WIDTH + 2.0 * pad, TRAY_MENU_BASE_HEIGHT + 2.0 * pad)
        .decorations(false)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .visible(false);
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
    let window = builder.build().map_err(|error| error.to_string())?;

    platform::apply_tool_window_style(&window);
    if !win10_frame {
        platform::apply_rounded_window_corners(&window);
    }

    let blur_app = app.clone();
    window.on_window_event(move |event| {
        if let WindowEvent::Focused(false) = event {
            let menu_visible = blur_app
                .get_webview_window(TRAY_MENU_LABEL)
                .and_then(|w| w.is_visible().ok())
                .unwrap_or(false);
            if !menu_visible {
                hide_tray_preview(&blur_app);
            } else {
                handle_tray_menu_blur(&blur_app);
            }
        }
    });
    Ok(())
}

pub fn ensure_tray_preview_window(app: &AppHandle) -> Result<(), String> {
    if is_app_exiting(app) || app.get_webview_window(TRAY_PREVIEW_LABEL).is_some() {
        return Ok(());
    }
    let _build_guard = tray_window_build_lock()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if is_app_exiting(app) || app.get_webview_window(TRAY_PREVIEW_LABEL).is_some() {
        return Ok(());
    }
    let win10_frame = platform::uses_css_rounded_frame();
    let pad = if win10_frame {
        platform::WIN10_POPUP_SHADOW_PAD
    } else {
        0.0
    };
    let url = if win10_frame {
        "index.html?view=tray-preview&frame=win10"
    } else {
        "index.html?view=tray-preview"
    };
    let mut builder =
        webview_window_builder(app, TRAY_PREVIEW_LABEL, WebviewUrl::App(url.into()))
            .title("DayNote Preview")
            .inner_size(
                TRAY_PREVIEW_WIDTH + 2.0 * pad,
                TRAY_PREVIEW_HEIGHT + 2.0 * pad,
            )
            .decorations(false)
            .resizable(false)
            .maximizable(false)
            .minimizable(false)
            .always_on_top(true)
            .skip_taskbar(true)
            .visible(false)
            .focused(false);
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
    let window = builder.build().map_err(|error| error.to_string())?;

    platform::apply_tool_window_style(&window);
    if !win10_frame {
        platform::apply_rounded_window_corners(&window);
    }

    let event_app = app.clone();
    let close_win = window.clone();
    window.on_window_event(move |event| match event {
        WindowEvent::Focused(false) => {
            handle_tray_menu_blur(&event_app);
        }
        WindowEvent::CloseRequested { api, .. } => {
            if !is_app_exiting(&event_app) {
                api.prevent_close();
                platform::hide_window(&close_win);
            }
        }
        _ => {}
    });
    Ok(())
}

/// Pre-creates the hidden `tray-menu` and `tray-preview` windows synchronously on a blocking
/// worker thread so startup can sequence them after visible sticky notes without hammering the
/// Win32 main thread with concurrent WebView2 builds.
pub fn prewarm_tray_menu_blocking(app: &AppHandle) {
    let _ = ensure_tray_menu_window(app);
    let _ = ensure_tray_preview_window(app);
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
    let (session_gen, preview_gen) = app
        .try_state::<TrayMenuState>()
        .map(|state| (state.current_session_gen(), state.next_preview_gen()))
        .unwrap_or((0, 0));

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
    if app.get_webview_window(TRAY_PREVIEW_LABEL).is_none() {
        return Ok(());
    }
    let is_still_current = |handle: &AppHandle| -> bool {
        let tray_visible = handle
            .get_webview_window(TRAY_MENU_LABEL)
            .and_then(|w| w.is_visible().ok())
            .unwrap_or(false);
        let gen_current = handle
            .try_state::<TrayMenuState>()
            .map(|state| {
                state.is_session_current(session_gen) && state.is_preview_current(preview_gen)
            })
            .unwrap_or(true);
        tray_visible && gen_current
    };
    if !is_still_current(app) {
        return Ok(());
    }

    if let Some(state) = app.try_state::<TrayMenuState>() {
        if !state.set_latest_preview_if_current(session_gen, preview_gen, summary.clone()) {
            return Ok(());
        }
    }

    let pad = platform::popup_shadow_pad_logical();
    let preview_w = TRAY_PREVIEW_WIDTH + 2.0 * pad;
    let preview_h = TRAY_PREVIEW_HEIGHT + 2.0 * pad;
    let (px, py) = compute_tray_preview_position_with_pad(
        tray_rect,
        work_rect,
        anchor_offset_y,
        preview_w,
        preview_h,
        scale,
        pad,
    );

    // Final visibility & session-generation check + show run on the UI main thread so an
    // in-flight worker preview call can never reveal `tray-preview` after `hide_tray_menu`.
    let app_handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        let Some(preview_win) = app_handle.get_webview_window(TRAY_PREVIEW_LABEL) else {
            return;
        };
        let tray_visible = app_handle
            .get_webview_window(TRAY_MENU_LABEL)
            .and_then(|w| w.is_visible().ok())
            .unwrap_or(false);
        let gen_current = app_handle
            .try_state::<TrayMenuState>()
            .map(|state| {
                state.is_session_current(session_gen) && state.is_preview_current(preview_gen)
            })
            .unwrap_or(true);
        if !tray_visible || !gen_current {
            platform::hide_window(&preview_win);
            return;
        }
        let _ = preview_win.set_size(LogicalSize::new(preview_w, preview_h));
        let _ = preview_win.set_position(PhysicalPosition::new(px, py));
        let _ = app_handle.emit_to(TRAY_PREVIEW_LABEL, TRAY_PREVIEW_EVENT, &summary);
        platform::show_topmost_window_no_activate_on_main_thread(&preview_win);
    });
    Ok(())
}

const TRAY_ICON_ID: &str = "daynote-tray";

pub fn refresh_tray_tooltip(app: &AppHandle) {
    if let Some(tray) = app.tray_by_id(TRAY_ICON_ID) {
        let tooltip = crate::i18n::tray_tooltip(crate::i18n::current_language());
        let _ = tray.set_tooltip(Some(tooltip));
    }
}

pub fn remove_tray_icon(app: &AppHandle) {
    let _ = app.remove_tray_by_id(TRAY_ICON_ID);
}

pub fn setup_tray(app: &AppHandle) -> tauri::Result<()> {
    let tooltip = crate::i18n::tray_tooltip(crate::i18n::current_language());
    TrayIconBuilder::with_id(TRAY_ICON_ID)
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
    hide_tray_preview(app);
    let app_handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        show_tray_menu_blocking(&app_handle, position, rect);
    });
}

fn show_tray_menu_blocking(app: &AppHandle, position: PhysicalPosition<f64>, rect: Rect) {
    crate::note_popup::hide_note_popup(app);
    let session_gen = app
        .try_state::<TrayMenuState>()
        .map(|state| state.bump_session_gen())
        .unwrap_or(0);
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
    let pad = platform::popup_shadow_pad_logical();
    let max_fit_height = ((work_rect.height as f64 / scale.max(0.5)) - 16.0).max(240.0);
    let height = height.min(max_fit_height);
    let outer_width = TRAY_MENU_WIDTH + 2.0 * pad;
    let outer_height = height + 2.0 * pad;
    let (px, py) = compute_tray_menu_position_with_pad(
        tray_x,
        tray_y,
        tray_w,
        tray_h,
        work_rect,
        outer_width,
        outer_height,
        scale,
        pad,
    );

    if app.get_webview_window(TRAY_MENU_LABEL).is_none() {
        let _ = ensure_tray_menu_window(app);
    }
    if app.get_webview_window(TRAY_MENU_LABEL).is_none() {
        return;
    }

    // Perform final session check + geometry + taskbar suppression + show atomically on the main
    // UI thread so a stale show can never resurrect the popup after `hide_tray_menu` and Windows
    // never registers a taskbar tab for `tray-menu`.
    let app_handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        if is_app_exiting(&app_handle) {
            return;
        }
        let still_current = app_handle
            .try_state::<TrayMenuState>()
            .map(|state| state.is_session_current(session_gen))
            .unwrap_or(true);
        if !still_current {
            return;
        }
        let Some(window) = app_handle.get_webview_window(TRAY_MENU_LABEL) else {
            return;
        };
        let _ = window.set_size(LogicalSize::new(outer_width, outer_height));
        let _ = app_handle.emit_to(TRAY_MENU_LABEL, TRAY_REFRESH_EVENT, &snapshot);
        let _ = window.set_position(PhysicalPosition::new(px, py));
        if let Some(state) = app_handle.try_state::<TrayMenuState>() {
            state.mark_shown();
        }
        let _ = window.show();
        let _ = window.unminimize();
        platform::apply_tool_window_style(&window);
        platform::raise_window_topmost_on_main_thread(&window);
        let _ = window.set_focus();
    });
}
