use std::collections::HashMap;

use daynote_core::{Note, NoteColor, NoteStore, TabGroupMeta};
use serde::Serialize;
use tauri::window::Color;
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder};
use uuid::Uuid;

use crate::commands::AppState;
use crate::dock::{DockManager, DockStatePayload};
use crate::settings::{DockHideMode, ShortcutConfig};

use super::registry::{TabSummary, WindowHost, WindowRegistry, WindowTabsPayload};
use super::WINDOW_TABS_CHANGED_EVENT;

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
pub(super) fn parse_e2e_cdp_browser_args(raw_port: Option<&str>) -> Option<String> {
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

pub(super) fn note_background_color(color: NoteColor) -> (Color, &'static str) {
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
pub(super) fn build_bootstrap_script(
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

pub(super) fn tab_summary_from_note(note: &Note) -> TabSummary {
    TabSummary {
        id: note.meta.id.clone(),
        title: note.meta.title.clone(),
        color: note.meta.color,
    }
}

pub(super) fn resolve_group_window_tabs(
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

/// Returns `true` only for sticky note windows (`note-*`), excluding the shared `note-popup` overlay.
pub(crate) fn is_sticky_note_window_label(label: &str) -> bool {
    label.starts_with("note-") && label != crate::note_popup::NOTE_POPUP_LABEL
}
