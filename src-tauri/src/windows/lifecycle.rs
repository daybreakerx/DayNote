use std::collections::HashSet;
use std::thread;
use std::time::Duration;

use daynote_core::{DockEdge, Note, TabGroupMeta};
use tauri::window::Color;
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, WebviewUrl, WindowEvent};

use crate::commands::AppState;
use crate::dock::{
    clamp_window_to_monitors, compute_expanded_position, read_all_monitor_work_areas,
    read_window_and_work_area, read_window_rect, DockManager, RectPx,
};
use crate::platform;
use crate::settings::{
    current_dock_handle_length, current_dock_hide_mode, current_dock_peek_width,
    current_dock_strip_width, current_note_font_size, current_shortcuts,
};

use super::bootstrap::{
    build_bootstrap_script, emit_window_tabs_changed, new_window_label, note_background_color,
    resolve_group_window_tabs, resolve_window_label, tab_summary_from_note, webview_window_builder,
};
use super::close::request_graceful_close;
use super::registry::{
    MergePreviewPayload, TabSummary, WindowHost, WindowRegistry, WindowTabsPayload,
};
use super::MERGE_PREVIEW_EVENT;

const REVEAL_FALLBACK_TIMEOUT_MS: u64 = 1500;

/// Idempotently reveals a hidden-during-boot window, applies platform taskbar suppression
/// after `show()` (required by Windows `ITaskbarList::DeleteTab`), and marks `DockManager` ready.
pub fn reveal_window_once(app: &AppHandle, label_or_note_id: &str, focus: bool) {
    let label = resolve_window_label(app, label_or_note_id)
        .unwrap_or_else(|| label_or_note_id.to_string());
    let Some(win) = app.get_webview_window(&label) else {
        return;
    };
    let dock_manager = app.state::<DockManager>();
    let already_revealed = dock_manager.is_revealed(&label);
    let pending_focus = app
        .try_state::<WindowRegistry>()
        .map(|registry| registry.take_focus_on_reveal(&label))
        .unwrap_or(false);
    let should_focus = focus || pending_focus;

    if should_focus && dock_manager.is_docked_hidden(&label) {
        dock_manager.expand_window_if_hidden(
            app,
            &label,
            crate::telemetry::DockExpandTrigger::Toolbar,
        );
    }

    if !already_revealed || should_focus {
        let show_win = win.clone();
        let _ = app.run_on_main_thread(move || {
            let _ = show_win.show();
            if should_focus {
                let _ = show_win.unminimize();
                let _ = show_win.set_focus();
            }
            platform::apply_sticky_window_style(&show_win);
        });
    }

    let rect = read_window_rect(&win);
    let scale = win.scale_factor().ok().unwrap_or(1.0).max(0.5);
    dock_manager.mark_revealed(&label, rect, scale);
}

/// Focuses an already-revealed window immediately, or defers focus until the frontend
/// finishes its first paint and invokes `reveal_note_window` so newly created hidden
/// WebView2 windows never flash an unrendered surface.
pub fn focus_or_defer_reveal(app: &AppHandle, label_or_note_id: &str) {
    let label = resolve_window_label(app, label_or_note_id)
        .unwrap_or_else(|| label_or_note_id.to_string());
    if app.state::<DockManager>().is_revealed(&label) {
        reveal_window_once(app, &label, true);
    } else if let Some(registry) = app.try_state::<WindowRegistry>() {
        registry.mark_focus_on_reveal(&label);
    }
}

#[allow(clippy::too_many_arguments)]
fn open_host_window(
    app: &AppHandle,
    host: WindowHost,
    group_id: Option<String>,
    active_note: &Note,
    tabs: Vec<TabSummary>,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    pinned: bool,
    collapsed: bool,
    dock_edge: Option<DockEdge>,
    auto_focus_title: bool,
) -> Result<String, String> {
    let label = new_window_label();
    let win10_frame = platform::uses_css_rounded_frame();
    let url = WebviewUrl::App(
        if win10_frame {
            format!(
                "index.html?windowLabel={}&noteId={}&frame=win10",
                label, active_note.meta.id
            )
        } else {
            format!(
                "index.html?windowLabel={}&noteId={}",
                label, active_note.meta.id
            )
        }
        .into(),
    );
    let width = width.max(240.0);
    let height = if collapsed { 44.0 } else { height.max(180.0) };
    let effective_topmost = pinned || dock_edge.is_some();
    let (bg_color, bg_hex) = note_background_color(active_note.meta.color);
    let bootstrap_bg = if win10_frame { "transparent" } else { bg_hex };

    let registry = app.state::<WindowRegistry>().inner().clone();
    let dock_manager = app.state::<DockManager>().inner().clone();

    // Register before `build()` so an early frontend `reveal_note_window` IPC can never
    // race ahead of registration; clean up if `build()` fails.
    registry.register(label.clone(), host);
    if let Some(ref gid) = group_id {
        let member_ids: Vec<String> = tabs.iter().map(|t| t.id.clone()).collect();
        registry.set_group_members(gid, member_ids);
    }
    dock_manager.register_window(
        &label,
        &active_note.meta.id,
        tabs.len(),
        dock_edge,
        pinned,
        collapsed,
        None,
    );

    let dock_state = dock_manager.get_dock_state(&label);
    let shortcuts = current_shortcuts(app);
    let dock_hide_mode = current_dock_hide_mode(app);
    let dock_strip_width = current_dock_strip_width(app);
    let dock_peek_width = current_dock_peek_width(app);
    let dock_handle_length = current_dock_handle_length(app);
    let note_font_size = current_note_font_size(app);
    let bootstrap_script = build_bootstrap_script(
        &label,
        group_id.as_deref(),
        active_note,
        &tabs,
        pinned,
        collapsed,
        bootstrap_bg,
        dock_state,
        auto_focus_title,
        shortcuts,
        dock_hide_mode,
        dock_strip_width,
        dock_peek_width,
        dock_handle_length,
        note_font_size,
    );

    let mut builder = webview_window_builder(app, &label, url)
        .title("DayNote")
        .visible(false)
        .skip_taskbar(true)
        .initialization_script(&bootstrap_script)
        .decorations(false)
        .resizable(true)
        .maximizable(false)
        .always_on_top(effective_topmost)
        .inner_size(width, height)
        .min_inner_size(240.0, 44.0)
        .position(x, y);
    builder = if win10_frame {
        builder
            .transparent(true)
            .shadow(false)
            .background_color(Color(0, 0, 0, 0))
    } else {
        builder.background_color(bg_color).shadow(true)
    };

    let window = match builder.build() {
        Ok(win) => win,
        Err(e) => {
            registry.remove(&label);
            dock_manager.unregister_window(&label);
            return Err(e.to_string());
        }
    };

    platform::apply_tool_window_style(&window);
    if !win10_frame {
        platform::apply_rounded_window_corners(&window);
    }

    // Ensure restored windows are visible on an active monitor, and align docked notes cleanly.
    if let Some((win_rect, work_rect, scale)) = read_window_and_work_area(&window) {
        if let Some(edge) = dock_edge {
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
        dock_manager.set_scale_factor(&label, scale);
    }

    if let Some(initial_rect) = read_window_rect(&window) {
        dock_manager.set_last_known_rect(&label, initial_rect);
    }

    let event_app = app.clone();
    let event_label = label.clone();
    let event_registry = registry.clone();
    window.on_window_event(move |event| match event {
        WindowEvent::Focused(true) => {
            dock_manager.on_window_focused(&event_app, &event_label);
            crate::cheatsheet::on_note_window_focused(&event_app, &event_label);
        }
        WindowEvent::Focused(false) => {
            platform::hide_native_tooltip_for_owner(&event_label);
            dock_manager.on_window_unfocused(&event_label);
        }
        WindowEvent::Moved(pos) => {
            platform::hide_native_tooltip_for_owner(&event_label);
            crate::note_popup::hide_note_popup_for_owner(&event_app, &event_label);
            dock_manager.on_window_moved(&event_label, *pos);
        }
        WindowEvent::Resized(_) => {
            platform::hide_native_tooltip_for_owner(&event_label);
            crate::note_popup::hide_note_popup_for_owner(&event_app, &event_label);
            dock_manager.on_window_resized(&event_label);
        }
        WindowEvent::CloseRequested { api, .. } => {
            // Intercept every close source (OS X / Alt+F4 / close()) so frontend buffers
            // are flushed before destroying the WebView; timeout guarantees closure.
            api.prevent_close();
            request_graceful_close(&event_app, &event_label);
        }
        WindowEvent::Destroyed => {
            platform::hide_native_tooltip_for_owner(&event_label);
            crate::note_popup::hide_note_popup_for_owner(&event_app, &event_label);
            event_registry.remove(&event_label);
            dock_manager.unregister_window_and_rebalance(&event_app, &event_label);
            crate::cheatsheet::on_note_window_destroyed(&event_app, &event_label);
            if let Some(sync) = event_app.try_state::<crate::sync::SyncManager>() {
                sync.clear_window_editing_dirty(&event_label);
            }
            if let Some(state) = event_app.try_state::<AppState>() {
                if let Ok(mut seqs) = state.buffer_save_seqs.lock() {
                    seqs.remove(&event_label);
                }
            }
        }
        _ => {}
    });

    if auto_focus_title {
        // Defer focus until the frontend completes its first paint and invokes
        // `reveal_note_window`, preventing a brief unrendered WebView2 flash.
        focus_or_defer_reveal(app, &label);
    }

    // Safety fallback: guarantee the window becomes visible even if frontend reveal never fires.
    let fallback_app = app.clone();
    let fallback_label = label.clone();
    let fallback_focus = auto_focus_title;
    thread::spawn(move || {
        thread::sleep(Duration::from_millis(REVEAL_FALLBACK_TIMEOUT_MS));
        if fallback_app
            .state::<DockManager>()
            .is_revealed(&fallback_label)
        {
            return;
        }
        let main_app = fallback_app.clone();
        let main_label = fallback_label.clone();
        let _ = fallback_app.run_on_main_thread(move || {
            if !main_app.state::<DockManager>().is_revealed(&main_label) {
                reveal_window_once(&main_app, &main_label, fallback_focus);
            }
        });
    });

    Ok(label)
}

pub fn open_note_window(
    app: &AppHandle,
    note: &Note,
    auto_focus_title: bool,
) -> Result<String, String> {
    let registry = app.state::<WindowRegistry>();

    if let Some(existing_label) = registry.label_for_single_note(&note.meta.id) {
        if app.get_webview_window(&existing_label).is_some() {
            focus_or_defer_reveal(app, &existing_label);
            return Ok(existing_label);
        }
        registry.remove(&existing_label);
    }

    // If the note belongs to a tab group, open/focus that group window instead of duplicating.
    let hosting_group = {
        let state = app.state::<AppState>();
        let store = state.store.lock().map_err(|e| e.to_string())?;
        store
            .find_group_for_note(&note.meta.id)
            .map_err(|e| e.to_string())?
    };
    if let Some(group) = hosting_group {
        return open_group_window(app, &group, auto_focus_title);
    }

    let tabs = vec![tab_summary_from_note(note)];
    open_host_window(
        app,
        WindowHost::Single(note.meta.id.clone()),
        None,
        note,
        tabs,
        note.meta.x,
        note.meta.y,
        note.meta.width,
        note.meta.height,
        note.meta.pinned,
        note.meta.collapsed,
        note.meta.dock_edge,
        auto_focus_title,
    )
}

pub fn open_group_window(
    app: &AppHandle,
    group: &TabGroupMeta,
    auto_focus_title: bool,
) -> Result<String, String> {
    let registry = app.state::<WindowRegistry>();

    if let Some(existing_label) = registry.label_for_group(&group.id) {
        if app.get_webview_window(&existing_label).is_some() {
            focus_or_defer_reveal(app, &existing_label);
            let _ = emit_window_tabs_changed(app, &existing_label);
            return Ok(existing_label);
        }
        registry.remove(&existing_label);
    }

    let (active_note, tabs) = {
        let state = app.state::<AppState>();
        let store = state.store.lock().map_err(|e| e.to_string())?;
        resolve_group_window_tabs(&store, group)?
    };

    let (host, group_id) = if tabs.len() == 1 && group.note_ids.len() == 1 {
        (WindowHost::Single(active_note.meta.id.clone()), None)
    } else {
        (WindowHost::Group(group.id.clone()), Some(group.id.clone()))
    };

    open_host_window(
        app,
        host,
        group_id,
        &active_note,
        tabs,
        group.x,
        group.y,
        group.width,
        group.height,
        group.pinned,
        group.collapsed,
        group.dock_edge,
        auto_focus_title,
    )
}

/// Restores every visible `TabGroupMeta` once and every visible ungrouped `Note` once.
pub fn restore_visible_windows(app: &AppHandle) -> Result<(), String> {
    let (groups, notes, unreadable_ids) = {
        let state = app.state::<AppState>();
        let store = state.store.lock().map_err(|e| e.to_string())?;
        let groups = store.list_tab_groups().map_err(|e| e.to_string())?;
        let notes = store.list_notes().map_err(|e| e.to_string())?;
        let unreadable_ids = store.unreadable_note_ids();
        (groups, notes, unreadable_ids)
    };

    let mut grouped_note_ids: HashSet<String> = HashSet::new();
    for group in &groups {
        for note_id in &group.note_ids {
            grouped_note_ids.insert(note_id.clone());
        }
    }

    for group in &groups {
        if group.visible && group.note_ids.iter().any(|id| !unreadable_ids.contains(id)) {
            let _ = open_group_window(app, group, false);
        }
    }

    for note in &notes {
        if note.meta.visible
            && !grouped_note_ids.contains(&note.meta.id)
            && !unreadable_ids.contains(&note.meta.id)
        {
            let _ = open_note_window(app, note, false);
        }
    }

    Ok(())
}

/// Merges `source_label`'s hosted note(s) into `target_label` without recreating `target_label`.
pub fn merge_windows_into_target(
    app: &AppHandle,
    target_label: &str,
    source_label: &str,
) -> Result<WindowTabsPayload, String> {
    if target_label == source_label {
        return Err("cannot merge a window into itself".to_string());
    }

    let registry = app.state::<WindowRegistry>();
    let target_host = registry
        .host_for_label(target_label)
        .ok_or_else(|| format!("target window not registered: {target_label}"))?;
    let source_host = registry
        .host_for_label(source_label)
        .ok_or_else(|| format!("source window not registered: {source_label}"))?;

    let group = {
        let state = app.state::<AppState>();
        let store = state.store.lock().map_err(|e| e.to_string())?;

        let (source_ids, source_active_id) = match &source_host {
            WindowHost::Single(note_id) => (vec![note_id.clone()], note_id.clone()),
            WindowHost::Group(group_id) => {
                let src_group = store.get_tab_group(group_id).map_err(|e| e.to_string())?;
                (src_group.note_ids, src_group.active_note_id)
            }
        };

        let target_id = match &target_host {
            WindowHost::Single(note_id) => note_id.clone(),
            WindowHost::Group(group_id) => group_id.clone(),
        };

        store
            .merge_into_group(&target_id, &source_ids, Some(&source_active_id))
            .map_err(|e| e.to_string())?
    };

    crate::watcher::mark_internal_write(app);

    // Clear merge preview highlight on target window.
    let _ = app.emit_to(
        target_label,
        MERGE_PREVIEW_EVENT,
        MergePreviewPayload {
            active: false,
            incoming_count: 0,
        },
    );

    // Update registry: target stays open in place, source is removed.
    registry.set_host(target_label, WindowHost::Group(group.id.clone()));
    registry.set_group_members(&group.id, group.note_ids.clone());
    if let WindowHost::Group(old_src_gid) = source_host {
        if old_src_gid != group.id {
            registry.remove_group_members(&old_src_gid);
        }
    }
    registry.remove(source_label);

    // Unregister source window from DockManager & close it.
    if let Some(dock) = app.try_state::<DockManager>() {
        dock.unregister_window_and_rebalance(app, source_label);
        dock.update_flags(app, target_label, Some(group.pinned), Some(group.collapsed));
    }
    request_graceful_close(app, source_label);

    let payload = emit_window_tabs_changed(app, target_label)?;

    if let Some(target_win) = app.get_webview_window(target_label) {
        let _ = target_win.set_focus();
    }
    crate::cheatsheet::on_note_window_focused(app, target_label);
    crate::tray::emit_tray_refresh(app);
    crate::telemetry::record_event(
        app,
        crate::telemetry::TelemetryEvent::TabAction(crate::telemetry::TabActionProps {
            action: crate::telemetry::TabActionKind::Merge,
        }),
    );

    Ok(payload)
}
