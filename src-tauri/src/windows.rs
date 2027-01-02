use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::Duration;

use daynote_core::{DockEdge, Note, NoteColor, NoteStore, TabGroupMeta};
use serde::Serialize;
use tauri::window::Color;
use tauri::{
    AppHandle, Emitter, Manager, PhysicalPosition, WebviewUrl, WebviewWindowBuilder, WindowEvent,
};
use uuid::Uuid;

use crate::commands::AppState;
use crate::dock::{
    clamp_window_to_monitors, compute_expanded_position, read_all_monitor_work_areas,
    read_window_and_work_area, read_window_rect, DockManager, DockStatePayload, RectPx,
};
use crate::platform;
use crate::settings::{
    current_dock_handle_length, current_dock_hide_mode, current_dock_peek_width,
    current_dock_strip_width, current_note_font_size, current_shortcuts, DockHideMode,
    ShortcutConfig,
};

const REVEAL_FALLBACK_TIMEOUT_MS: u64 = 1500;

pub const WINDOW_TABS_CHANGED_EVENT: &str = "daynote://window-tabs-changed";
pub const MERGE_PREVIEW_EVENT: &str = "daynote://merge-preview";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WindowHost {
    Single(String),
    Group(String),
}

#[derive(Default)]
struct WindowRegistryInner {
    hosts: HashMap<String, WindowHost>,
    group_members: HashMap<String, Vec<String>>,
    pending_focus_on_reveal: HashSet<String>,
}

#[derive(Clone, Default)]
pub struct WindowRegistry {
    inner: Arc<Mutex<WindowRegistryInner>>,
}

impl WindowRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&self, label: String, host: WindowHost) {
        if let Ok(mut guard) = self.inner.lock() {
            guard.hosts.insert(label, host);
        }
    }

    pub fn set_host(&self, label: &str, host: WindowHost) {
        if let Ok(mut guard) = self.inner.lock() {
            guard.hosts.insert(label.to_string(), host);
        }
    }

    pub fn remove(&self, label: &str) -> Option<WindowHost> {
        let mut guard = self.inner.lock().ok()?;
        guard.pending_focus_on_reveal.remove(label);
        let removed = guard.hosts.remove(label);
        if let Some(WindowHost::Group(ref group_id)) = removed {
            guard.group_members.remove(group_id);
        }
        removed
    }

    pub fn mark_focus_on_reveal(&self, label: &str) {
        if let Ok(mut guard) = self.inner.lock() {
            guard.pending_focus_on_reveal.insert(label.to_string());
        }
    }

    pub fn take_focus_on_reveal(&self, label: &str) -> bool {
        self.inner
            .lock()
            .ok()
            .map(|mut guard| guard.pending_focus_on_reveal.remove(label))
            .unwrap_or(false)
    }

    pub fn host_for_label(&self, label: &str) -> Option<WindowHost> {
        self.inner
            .lock()
            .ok()
            .and_then(|guard| guard.hosts.get(label).cloned())
    }

    pub fn label_for_group(&self, group_id: &str) -> Option<String> {
        self.inner.lock().ok().and_then(|guard| {
            guard.hosts.iter().find_map(|(label, host)| match host {
                WindowHost::Group(id) if id == group_id => Some(label.clone()),
                _ => None,
            })
        })
    }

    pub fn label_for_single_note(&self, note_id: &str) -> Option<String> {
        self.inner.lock().ok().and_then(|guard| {
            guard.hosts.iter().find_map(|(label, host)| match host {
                WindowHost::Single(id) if id == note_id => Some(label.clone()),
                _ => None,
            })
        })
    }

    pub fn find_label_for_note(&self, note_id: &str, store: &NoteStore) -> Option<String> {
        if let Some(label) = self.label_for_single_note(note_id) {
            return Some(label);
        }
        if let Ok(Some(group)) = store.find_group_for_note(note_id) {
            if let Some(label) = self.label_for_group(&group.id) {
                return Some(label);
            }
        }
        None
    }

    pub fn set_group_members(&self, group_id: &str, note_ids: Vec<String>) {
        if let Ok(mut guard) = self.inner.lock() {
            guard.group_members.insert(group_id.to_string(), note_ids);
        }
    }

    pub fn known_group_members(&self, group_id: &str) -> Option<Vec<String>> {
        self.inner
            .lock()
            .ok()
            .and_then(|guard| guard.group_members.get(group_id).cloned())
    }

    pub fn remove_group_members(&self, group_id: &str) {
        if let Ok(mut guard) = self.inner.lock() {
            guard.group_members.remove(group_id);
        }
    }

    pub fn all_entries(&self) -> Vec<(String, WindowHost)> {
        self.inner
            .lock()
            .map(|guard| {
                guard
                    .hosts
                    .iter()
                    .map(|(k, v)| (k.clone(), v.clone()))
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn clear(&self) {
        if let Ok(mut guard) = self.inner.lock() {
            guard.hosts.clear();
            guard.group_members.clear();
            guard.pending_focus_on_reveal.clear();
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TabSummary {
    pub id: String,
    pub title: String,
    pub color: NoteColor,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowTabsPayload {
    pub window_label: String,
    pub group_id: Option<String>,
    pub active_note: Note,
    pub tabs: Vec<TabSummary>,
    pub pinned: bool,
    pub collapsed: bool,
    pub dock_edge: Option<DockEdge>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MergePreviewPayload {
    pub active: bool,
    pub incoming_count: usize,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct WindowBootstrapPayload<'a> {
    window_label: &'a str,
    group_id: Option<&'a str>,
    note: &'a Note,
    tabs: &'a [TabSummary],
    pinned: bool,
    collapsed: bool,
    dock_state: DockStatePayload,
    auto_focus_title: bool,
    shortcuts: ShortcutConfig,
    dock_hide_mode: DockHideMode,
    dock_strip_width: u32,
    dock_peek_width: u32,
    dock_handle_length: u32,
    note_font_size: u32,
    resolved_language: crate::i18n::ResolvedLanguage,
}

#[cfg(debug_assertions)]
fn parse_e2e_cdp_browser_args(raw_port: Option<&str>) -> Option<String> {
    let port = raw_port
        .and_then(|raw| raw.trim().parse::<u16>().ok())
        .filter(|&port| port > 0)?;
    Some(format!("--remote-debugging-port={port}"))
}

#[cfg(debug_assertions)]
fn resolve_e2e_cdp_browser_args() -> Option<String> {
    let raw = std::env::var("DAYNOTE_E2E_CDP_PORT").ok();
    parse_e2e_cdp_browser_args(raw.as_deref())
}

/// Creates a webview window builder with profile WebView data-directory isolation
/// and synchronous initial resolved language applied.
pub fn webview_window_builder<'a>(
    app: &'a AppHandle,
    label: &str,
    url: WebviewUrl,
) -> WebviewWindowBuilder<'a, tauri::Wry, AppHandle> {
    let lang_json = serde_json::to_string(&crate::i18n::current_language())
        .unwrap_or_else(|_| "\"zh-CN\"".to_string());
    let mut builder = WebviewWindowBuilder::new(app, label, url)
        .initialization_script(&format!("window.__DAYNOTE_RESOLVED_LANG__ = {lang_json};"));
    if let Some(data_dir) = crate::settings::resolve_webview_data_dir(app) {
        builder = builder.data_directory(data_dir);
    }
    // Modern WebView2 Runtime ignores WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS when wry passes
    // CoreWebView2EnvironmentOptions via API. Pass the validated loopback CDP port explicitly
    // in debug builds only so Release builds remain completely untouched.
    #[cfg(debug_assertions)]
    if let Some(args) = resolve_e2e_cdp_browser_args() {
        builder = builder.additional_browser_args(&args);
    }
    builder
}

pub fn new_window_label() -> String {
    format!("note-win-{}", Uuid::new_v4())
}

#[allow(dead_code)]
pub fn window_label_for_note(id: &str) -> String {
    format!("note-{id}")
}

/// Resolves an incoming identifier (either a registered `window_label`, a `group_id`, or a
/// `note_id`) to its currently registered sticky window label.
pub fn resolve_window_label(app: &AppHandle, label_or_id: &str) -> Option<String> {
    let registry = app.try_state::<WindowRegistry>()?;
    if registry.host_for_label(label_or_id).is_some() {
        return Some(label_or_id.to_string());
    }
    if let Some(label) = registry.label_for_single_note(label_or_id) {
        return Some(label);
    }
    if let Some(label) = registry.label_for_group(label_or_id) {
        return Some(label);
    }
    if let Some(state) = app.try_state::<AppState>() {
        if let Ok(store) = state.store.lock() {
            if let Some(label) = registry.find_label_for_note(label_or_id, &store) {
                return Some(label);
            }
        }
    }
    None
}

/// Finds the preferred visible sticky note window label (preferring `LastFocusedNoteState`,
/// then falling back to any open visible or docked-hidden sticky note window).
pub fn find_preferred_visible_window_label(app: &AppHandle) -> Option<String> {
    let registry = app.try_state::<WindowRegistry>()?;
    let dock = app.try_state::<DockManager>();
    let is_open_sticky = |label: &str| -> bool {
        let Some(win) = app.get_webview_window(label) else {
            return false;
        };
        win.is_visible().unwrap_or(false)
            || dock.as_ref().is_some_and(|d| d.is_docked_hidden(label))
    };

    if let Some(last_label) = app
        .try_state::<crate::cheatsheet::LastFocusedNoteState>()
        .and_then(|state| state.get())
    {
        if registry.host_for_label(&last_label).is_some() && is_open_sticky(&last_label) {
            return Some(last_label);
        }
    }

    let mut labels: Vec<String> = registry
        .all_entries()
        .into_iter()
        .map(|(label, _)| label)
        .collect();
    labels.sort();

    for label in labels {
        if is_open_sticky(&label) {
            return Some(label);
        }
    }

    None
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

#[allow(clippy::too_many_arguments)]
fn build_bootstrap_script(
    window_label: &str,
    group_id: Option<&str>,
    note: &Note,
    tabs: &[TabSummary],
    pinned: bool,
    collapsed: bool,
    bg_css: &str,
    dock_state: DockStatePayload,
    auto_focus_title: bool,
    shortcuts: ShortcutConfig,
    dock_hide_mode: DockHideMode,
    dock_strip_width: u32,
    dock_peek_width: u32,
    dock_handle_length: u32,
    note_font_size: u32,
) -> String {
    let payload = WindowBootstrapPayload {
        window_label,
        group_id,
        note,
        tabs,
        pinned,
        collapsed,
        dock_state,
        auto_focus_title,
        shortcuts,
        dock_hide_mode,
        dock_strip_width,
        dock_peek_width,
        dock_handle_length,
        note_font_size,
        resolved_language: crate::i18n::current_language(),
    };
    let json = serde_json::to_string(&payload).unwrap_or_else(|_| "null".to_string());
    let safe_json = escape_js_json(&json);

    // Apply bg_css both immediately (if documentElement exists) and on DOMContentLoaded
    // so non-yellow notes never flash the fallback stylesheet background (and Windows 10
    // transparent CSS rounded corners keep a genuinely transparent document root).
    format!(
        "window.__DAYNOTE_BOOTSTRAP__ = {safe_json};\
         (function(){{\
           var applyBg = function(){{ if (document.documentElement) {{ document.documentElement.style.backgroundColor = '{bg_css}'; }} }};\
           applyBg();\
           document.addEventListener('DOMContentLoaded', applyBg, {{ once: true }});\
         }})();"
    )
}

fn tab_summary_from_note(note: &Note) -> TabSummary {
    TabSummary {
        id: note.meta.id.clone(),
        title: note.meta.title.clone(),
        color: note.meta.color,
    }
}

fn resolve_group_window_tabs(
    store: &NoteStore,
    group: &TabGroupMeta,
) -> Result<(Note, Vec<TabSummary>), String> {
    let notes = store.list_notes().map_err(|e| e.to_string())?;
    let unreadable_ids = store.unreadable_note_ids();
    let note_map: HashMap<String, Note> = notes
        .into_iter()
        .filter(|n| !unreadable_ids.contains(&n.meta.id))
        .map(|n| (n.meta.id.clone(), n))
        .collect();

    let mut tabs = Vec::with_capacity(group.note_ids.len());
    for id in &group.note_ids {
        if let Some(note) = note_map.get(id) {
            tabs.push(tab_summary_from_note(note));
        }
    }
    let active_note = note_map
        .get(&group.active_note_id)
        .or_else(|| group.note_ids.iter().find_map(|id| note_map.get(id)))
        .cloned()
        .ok_or_else(|| format!("tab group {} has no resolvable notes", group.id))?;

    Ok((active_note, tabs))
}

/// Builds a `WindowTabsPayload` from `NoteStore` and `WindowRegistry` for the given window label.
pub fn build_window_tabs_payload(
    app: &AppHandle,
    window_label: &str,
) -> Result<WindowTabsPayload, String> {
    let registry = app.state::<WindowRegistry>();
    let host = registry
        .host_for_label(window_label)
        .ok_or_else(|| format!("window not registered: {window_label}"))?;

    let state = app.state::<AppState>();
    let store = state.store.lock().map_err(|e| e.to_string())?;

    match host {
        WindowHost::Single(note_id) => {
            let note = store.get_note(&note_id).map_err(|e| e.to_string())?;
            let tabs = vec![tab_summary_from_note(&note)];
            Ok(WindowTabsPayload {
                window_label: window_label.to_string(),
                group_id: None,
                pinned: note.meta.pinned,
                collapsed: note.meta.collapsed,
                dock_edge: note.meta.dock_edge,
                active_note: note,
                tabs,
            })
        }
        WindowHost::Group(group_id) => {
            let group = store.get_tab_group(&group_id).map_err(|e| e.to_string())?;
            let (active_note, tabs) = resolve_group_window_tabs(&store, &group)?;

            registry.set_group_members(&group.id, group.note_ids.clone());

            Ok(WindowTabsPayload {
                window_label: window_label.to_string(),
                group_id: Some(group.id),
                active_note,
                tabs,
                pinned: group.pinned,
                collapsed: group.collapsed,
                dock_edge: group.dock_edge,
            })
        }
    }
}

/// Builds the latest `WindowTabsPayload`, updates `DockManager` metadata, notifies the
/// cheatsheet target if applicable, and emits `WINDOW_TABS_CHANGED_EVENT` to `window_label`.
pub fn emit_window_tabs_changed(
    app: &AppHandle,
    window_label: &str,
) -> Result<WindowTabsPayload, String> {
    let payload = build_window_tabs_payload(app, window_label)?;
    if let Some(dock) = app.try_state::<DockManager>() {
        dock.sync_window_tab_metadata(
            window_label,
            &payload.active_note.meta.id,
            payload.tabs.len(),
        );
        dock.refresh_window_handle(app, window_label);
    }
    let _ = app.emit_to(window_label, WINDOW_TABS_CHANGED_EVENT, &payload);
    crate::cheatsheet::notify_window_target_updated(app, window_label);
    Ok(payload)
}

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

pub const WINDOW_CLOSE_FLUSH_EVENT: &str = "daynote://window-close-flush";
const CLOSE_FLUSH_INITIAL_TIMEOUT_MS: u64 = 1500;
const CLOSE_FLUSH_ACKED_TIMEOUT_MS: u64 = 5000;

#[derive(Debug, Clone, Serialize)]
struct WindowCloseFlushPayload {
    token: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct PendingCloseState {
    token: u64,
    acked: bool,
}

static NEXT_CLOSE_TOKEN: AtomicU64 = AtomicU64::new(1);
static PENDING_CLOSE_TOKENS: OnceLock<Mutex<HashMap<String, PendingCloseState>>> = OnceLock::new();

fn pending_close_tokens() -> &'static Mutex<HashMap<String, PendingCloseState>> {
    PENDING_CLOSE_TOKENS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn mark_close_flush_acked(
    map: &mut HashMap<String, PendingCloseState>,
    label: &str,
    token: u64,
) -> bool {
    if let Some(state) = map.get_mut(label) {
        if state.token == token {
            state.acked = true;
            return true;
        }
    }
    false
}

pub fn ack_window_close_flush(label: &str, token: u64) -> bool {
    let Ok(mut map) = pending_close_tokens().lock() else {
        return false;
    };
    mark_close_flush_acked(&mut map, label, token)
}

fn request_graceful_close(app: &AppHandle, label: &str) {
    if app.get_webview_window(label).is_none() {
        return;
    }
    let token = NEXT_CLOSE_TOKEN.fetch_add(1, Ordering::Relaxed);
    {
        let Ok(mut map) = pending_close_tokens().lock() else {
            return;
        };
        if map.contains_key(label) {
            // A close attempt is already in flight with its own timeout fallback.
            return;
        }
        map.insert(label.to_string(), PendingCloseState { token, acked: false });
    }

    let _ = app.emit_to(label, WINDOW_CLOSE_FLUSH_EVENT, WindowCloseFlushPayload { token });

    let app_handle = app.clone();
    let label_owned = label.to_string();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_millis(CLOSE_FLUSH_INITIAL_TIMEOUT_MS)).await;
        let state_after_initial = pending_close_tokens()
            .lock()
            .ok()
            .and_then(|map| map.get(&label_owned).copied());
        match state_after_initial {
            Some(state) if state.token == token && state.acked => {
                let extra_ms =
                    CLOSE_FLUSH_ACKED_TIMEOUT_MS.saturating_sub(CLOSE_FLUSH_INITIAL_TIMEOUT_MS);
                tokio::time::sleep(Duration::from_millis(extra_ms)).await;
                let still_pending = pending_close_tokens()
                    .lock()
                    .ok()
                    .and_then(|map| map.get(&label_owned).copied())
                    .is_some_and(|s| s.token == token);
                if still_pending {
                    eprintln!(
                        "[DayNote] warn: window '{label_owned}' close flush timed out after {CLOSE_FLUSH_ACKED_TIMEOUT_MS}ms (acked)"
                    );
                    close_window_immediately(&app_handle, &label_owned, Some(token));
                }
            }
            Some(state) if state.token == token => {
                eprintln!(
                    "[DayNote] warn: window '{label_owned}' close flush timed out after {CLOSE_FLUSH_INITIAL_TIMEOUT_MS}ms (no ack)"
                );
                close_window_immediately(&app_handle, &label_owned, Some(token));
            }
            _ => {}
        }
    });
}

pub fn confirm_window_close(app: &AppHandle, label: &str, token: u64) {
    close_window_immediately(app, label, Some(token));
}

fn close_window_immediately(app: &AppHandle, label: &str, expected_token: Option<u64>) {
    {
        let Ok(mut map) = pending_close_tokens().lock() else {
            return;
        };
        match map.get(label) {
            Some(stored)
                if expected_token.map_or(true, |expected| expected == stored.token) =>
            {
                map.remove(label);
            }
            _ => return,
        }
    }

    if let Some(registry) = app.try_state::<WindowRegistry>() {
        registry.remove(label);
    }
    if let Some(dock) = app.try_state::<DockManager>() {
        dock.unregister_window_and_rebalance(app, label);
    }
    platform::remove_dock_handle(app, label);
    if let Some(sync) = app.try_state::<crate::sync::SyncManager>() {
        sync.clear_window_editing_dirty(label);
    }
    if let Some(state) = app.try_state::<AppState>() {
        if let Ok(mut seqs) = state.buffer_save_seqs.lock() {
            seqs.remove(label);
        }
    }
    if let Some(window) = app.get_webview_window(label) {
        let _ = window.destroy();
    }
}

pub fn close_window_by_label(app: &AppHandle, label: &str) {
    if let Some(registry) = app.try_state::<WindowRegistry>() {
        registry.remove(label);
    }
    if let Some(dock) = app.try_state::<DockManager>() {
        dock.unregister_window_and_rebalance(app, label);
    }
    platform::remove_dock_handle(app, label);
    request_graceful_close(app, label);
}

pub fn close_note_window(app: &AppHandle, id_or_label: &str) {
    let label = resolve_window_label(app, id_or_label)
        .unwrap_or_else(|| window_label_for_note(id_or_label));
    close_window_by_label(app, &label);
}

/// Returns `true` only for sticky note windows (`note-*`), excluding the shared `note-popup` overlay.
pub(crate) fn is_sticky_note_window_label(label: &str) -> bool {
    label.starts_with("note-") && label != crate::note_popup::NOTE_POPUP_LABEL
}

/// Requests graceful close on every note window and blocks the calling (blocking)
/// thread until all WebViews are flushed and destroyed, before store replacement.
pub fn close_all_note_windows_and_wait(app: &AppHandle, timeout: Duration) {
    let labels: Vec<String> = app
        .webview_windows()
        .keys()
        .filter(|label| is_sticky_note_window_label(label))
        .cloned()
        .collect();
    for label in &labels {
        request_graceful_close(app, label);
    }

    let deadline = std::time::Instant::now() + timeout;
    loop {
        let remaining: Vec<String> = labels
            .iter()
            .filter(|label| app.get_webview_window(label.as_str()).is_some())
            .cloned()
            .collect();
        if remaining.is_empty() {
            break;
        }
        if std::time::Instant::now() >= deadline {
            for label in remaining {
                close_window_immediately(app, &label, None);
            }
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }

    if let Some(registry) = app.try_state::<WindowRegistry>() {
        registry.clear();
    }
    if let Some(dock) = app.try_state::<DockManager>() {
        dock.clear_all(app);
    }
    platform::clear_all_dock_handles(app);
    if let Some(state) = app.try_state::<AppState>() {
        if let Ok(mut seqs) = state.buffer_save_seqs.lock() {
            seqs.clear();
        }
    }
    crate::cheatsheet::on_all_note_windows_closed(app);
}

/// Closes every open `note-*` window and clears `WindowRegistry` and `DockManager` runtime state.
pub fn close_all_note_windows(app: &AppHandle) {
    let labels: Vec<String> = app
        .webview_windows()
        .keys()
        .filter(|label| is_sticky_note_window_label(label))
        .cloned()
        .collect();
    if let Some(registry) = app.try_state::<WindowRegistry>() {
        registry.clear();
    }
    platform::clear_all_dock_handles(app);
    for label in labels {
        if let Some(dock) = app.try_state::<DockManager>() {
            dock.unregister_window(&label);
        }
        request_graceful_close(app, &label);
    }
    if let Some(dock) = app.try_state::<DockManager>() {
        dock.clear_all(app);
    }
    crate::cheatsheet::on_all_note_windows_closed(app);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_registry_tracks_single_group_and_transitions() {
        let registry = WindowRegistry::new();
        registry.register(
            "note-win-1".to_string(),
            WindowHost::Single("note-a".to_string()),
        );
        registry.register(
            "note-win-2".to_string(),
            WindowHost::Group("grp-1".to_string()),
        );

        assert_eq!(
            registry.host_for_label("note-win-1"),
            Some(WindowHost::Single("note-a".to_string()))
        );
        assert_eq!(
            registry.label_for_single_note("note-a").as_deref(),
            Some("note-win-1")
        );
        assert_eq!(
            registry.label_for_group("grp-1").as_deref(),
            Some("note-win-2")
        );
        assert_eq!(registry.all_entries().len(), 2);

        // Transition single -> group in place without changing label.
        registry.set_host("note-win-1", WindowHost::Group("grp-2".to_string()));
        assert_eq!(registry.label_for_single_note("note-a"), None);
        assert_eq!(
            registry.label_for_group("grp-2").as_deref(),
            Some("note-win-1")
        );

        assert_eq!(
            registry.remove("note-win-2"),
            Some(WindowHost::Group("grp-1".to_string()))
        );
        assert_eq!(registry.label_for_group("grp-1"), None);

        registry.mark_focus_on_reveal("note-win-1");
        assert!(registry.take_focus_on_reveal("note-win-1"));
        assert!(!registry.take_focus_on_reveal("note-win-1"));

        registry.mark_focus_on_reveal("note-win-1");
        registry.clear();
        assert!(registry.all_entries().is_empty());
        assert!(!registry.take_focus_on_reveal("note-win-1"));
    }

    #[test]
    fn new_window_label_matches_note_capability_prefix() {
        let label = new_window_label();
        assert!(label.starts_with("note-win-"));
        assert!(label.starts_with("note-"));
        assert!(is_sticky_note_window_label(&label));
        assert!(is_sticky_note_window_label("note-abc"));
        assert!(!is_sticky_note_window_label(crate::note_popup::NOTE_POPUP_LABEL));
        assert!(!is_sticky_note_window_label("settings"));
    }

    #[test]
    fn merge_preview_and_tab_summary_serialize_camel_case() {
        let preview = MergePreviewPayload {
            active: true,
            incoming_count: 3,
        };
        assert_eq!(
            serde_json::to_value(&preview).unwrap(),
            serde_json::json!({ "active": true, "incomingCount": 3 })
        );

        let tab = TabSummary {
            id: "n1".to_string(),
            title: "计划".to_string(),
            color: NoteColor::Mint,
        };
        assert_eq!(
            serde_json::to_value(&tab).unwrap(),
            serde_json::json!({ "id": "n1", "title": "计划", "color": "mint" })
        );
    }

    #[test]
    fn resolve_group_window_tabs_falls_back_when_first_active_note_is_non_utf8() {
        let dir = std::env::temp_dir().join(format!(
            "daynote-group-gbk-fallback-{}",
            Uuid::new_v4().simple()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let store = NoteStore::new(dir.clone()).unwrap();

        let first = store
            .create_note(Some(daynote_core::CreateNoteInput {
                title: Some("first-tab".to_string()),
                content: Some("first body".to_string()),
                ..Default::default()
            }))
            .unwrap();
        let second = store
            .create_note(Some(daynote_core::CreateNoteInput {
                title: Some("second-tab".to_string()),
                content: Some("second body".to_string()),
                ..Default::default()
            }))
            .unwrap();

        let group = store
            .merge_into_group(&first.meta.id, &[second.meta.id.clone()], Some(&first.meta.id))
            .unwrap();
        assert_eq!(group.note_ids[0], first.meta.id);
        assert_eq!(group.active_note_id, first.meta.id);

        // Overwrite the first/active tab on disk with invalid UTF-8 (GBK bytes).
        std::fs::write(dir.join("first-tab.md"), [0xC4, 0xE3, 0xBA, 0xC3]).unwrap();
        store.sync_directory().unwrap();
        assert!(store.unreadable_note_ids().contains(&first.meta.id));

        let (active_note, tabs) = resolve_group_window_tabs(&store, &group).unwrap();
        assert_eq!(active_note.meta.id, second.meta.id);
        assert_eq!(tabs.len(), 1);
        assert_eq!(tabs[0].id, second.meta.id);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn close_flush_ack_marks_matching_token_and_ignores_mismatch() {
        let mut map = HashMap::new();
        map.insert(
            "note-1".to_string(),
            PendingCloseState {
                token: 42,
                acked: false,
            },
        );
        assert!(!mark_close_flush_acked(&mut map, "note-1", 99));
        assert!(!map["note-1"].acked);
        assert!(!mark_close_flush_acked(&mut map, "note-missing", 42));
        assert!(mark_close_flush_acked(&mut map, "note-1", 42));
        assert!(map["note-1"].acked);
    }

    #[cfg(debug_assertions)]
    #[test]
    fn parse_e2e_cdp_browser_args_accepts_only_valid_numeric_ports() {
        assert_eq!(
            parse_e2e_cdp_browser_args(Some("9222")),
            Some("--remote-debugging-port=9222".to_string())
        );
        assert_eq!(
            parse_e2e_cdp_browser_args(Some(" 63213 ")),
            Some("--remote-debugging-port=63213".to_string())
        );
        assert_eq!(parse_e2e_cdp_browser_args(None), None);
        assert_eq!(parse_e2e_cdp_browser_args(Some("")), None);
        assert_eq!(parse_e2e_cdp_browser_args(Some("0")), None);
        assert_eq!(parse_e2e_cdp_browser_args(Some("70000")), None);
        assert_eq!(
            parse_e2e_cdp_browser_args(Some("9222 --disable-web-security")),
            None
        );
    }
}
