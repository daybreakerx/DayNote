use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use crate::commands::AppState;
use crate::dock::DockManager;
use crate::platform;

use super::bootstrap::{
    is_sticky_note_window_label, resolve_window_label, window_label_for_note,
};
use super::registry::WindowRegistry;
use super::WINDOW_CLOSE_FLUSH_EVENT;

const CLOSE_FLUSH_INITIAL_TIMEOUT_MS: u64 = 1500;
const CLOSE_FLUSH_ACKED_TIMEOUT_MS: u64 = 5000;

#[derive(Debug, Clone, Serialize)]
struct WindowCloseFlushPayload {
    token: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct PendingCloseState {
    pub(super) token: u64,
    pub(super) acked: bool,
}

static NEXT_CLOSE_TOKEN: AtomicU64 = AtomicU64::new(1);
static PENDING_CLOSE_TOKENS: OnceLock<Mutex<HashMap<String, PendingCloseState>>> = OnceLock::new();

fn pending_close_tokens() -> &'static Mutex<HashMap<String, PendingCloseState>> {
    PENDING_CLOSE_TOKENS.get_or_init(|| Mutex::new(HashMap::new()))
}

pub(super) fn mark_close_flush_acked(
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

pub(super) fn request_graceful_close(app: &AppHandle, label: &str) {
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
