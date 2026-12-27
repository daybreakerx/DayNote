use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::thread;
use std::time::Duration;

use tauri::{AppHandle, Manager, WebviewWindow, WindowEvent};

use crate::cheatsheet::CHEATSHEET_WINDOW_LABEL;
use crate::platform;
use crate::recovery::RECOVERY_WINDOW_LABEL;
use crate::settings::SETTINGS_WINDOW_LABEL;
use crate::updater::UPDATER_WINDOW_LABEL;

const UTILITY_REVEAL_FALLBACK_TIMEOUT_MS: u64 = 600;

static PENDING_REVEAL: OnceLock<Mutex<HashMap<String, u64>>> = OnceLock::new();
static NEXT_REVEAL_GEN: AtomicU64 = AtomicU64::new(1);

fn pending_map() -> &'static Mutex<HashMap<String, u64>> {
    PENDING_REVEAL.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn is_utility_window_label(label: &str) -> bool {
    matches!(
        label,
        SETTINGS_WINDOW_LABEL
            | CHEATSHEET_WINDOW_LABEL
            | UPDATER_WINDOW_LABEL
            | RECOVERY_WINDOW_LABEL
    )
}

/// Marks a whitelisted utility window as awaiting its first painted frame and returns its
/// unique generation token so stale fallback timers can never fire on a reopened window.
pub fn mark_pending(label: &str) -> u64 {
    if !is_utility_window_label(label) {
        return 0;
    }
    let gen = NEXT_REVEAL_GEN.fetch_add(1, Ordering::AcqRel);
    if let Ok(mut guard) = pending_map().lock() {
        guard.insert(label.to_string(), gen);
    }
    gen
}

pub fn is_pending(label: &str) -> bool {
    pending_map()
        .lock()
        .map(|guard| guard.contains_key(label))
        .unwrap_or(false)
}

fn is_pending_gen(label: &str, expected_gen: u64) -> bool {
    pending_map()
        .lock()
        .map(|guard| guard.get(label).copied() == Some(expected_gen))
        .unwrap_or(false)
}

pub fn clear_pending(label: &str) -> bool {
    pending_map()
        .lock()
        .map(|mut guard| guard.remove(label).is_some())
        .unwrap_or(false)
}

fn take_pending_if_matching(label: &str, expected_gen: u64) -> bool {
    pending_map()
        .lock()
        .map(|mut guard| {
            if guard.get(label).copied() == Some(expected_gen) {
                guard.remove(label);
                true
            } else {
                false
            }
        })
        .unwrap_or(false)
}

fn clear_pending_if_matching(label: &str, expected_gen: u64) {
    if let Ok(mut guard) = pending_map().lock() {
        if guard.get(label).copied() == Some(expected_gen) {
            guard.remove(label);
        }
    }
}

fn reveal_window_now(window: &WebviewWindow) {
    let win = window.clone();
    let _ = window.app_handle().run_on_main_thread(move || {
        let _ = win.show();
        let _ = win.unminimize();
        // On Windows, tao resets GWL_EXSTYLE inside show()/unminimize(); apply tool-window
        // style + ITaskbarList::DeleteTab synchronously on the main thread right afterwards.
        if win.label() == CHEATSHEET_WINDOW_LABEL {
            platform::apply_tool_window_style(&win);
        }
        let _ = win.set_focus();
    });
}

/// Focuses an already-created utility window unless it is still inside its initial hidden
/// render grace period (in which case we let deferred reveal show the painted first frame).
pub fn focus_existing_utility_window(window: &WebviewWindow) {
    if is_pending(window.label()) {
        return;
    }
    reveal_window_now(window);
}

/// Invoked by the `reveal_utility_window` IPC command once the utility window has painted.
pub fn reveal_utility_window(window: &WebviewWindow) -> Result<(), String> {
    let label = window.label();
    if !is_utility_window_label(label) {
        return Err(format!("unsupported utility window: {label}"));
    }
    clear_pending(label);
    reveal_window_now(window);
    Ok(())
}

/// Attaches destruction cleanup and spawns the 600ms fallback reveal timer for a newly
/// constructed hidden utility window.
pub fn attach_and_schedule_fallback(
    app: &AppHandle,
    window: &WebviewWindow,
    pending_gen: u64,
) {
    let label = window.label().to_string();
    let destroy_label = label.clone();
    window.on_window_event(move |event| {
        if let WindowEvent::Destroyed = event {
            clear_pending_if_matching(&destroy_label, pending_gen);
            platform::hide_native_tooltip_for_owner(&destroy_label);
        }
    });

    let fallback_app = app.clone();
    let fallback_label = label;
    thread::spawn(move || {
        thread::sleep(Duration::from_millis(UTILITY_REVEAL_FALLBACK_TIMEOUT_MS));
        if !is_pending_gen(&fallback_label, pending_gen) {
            return;
        }
        let main_app = fallback_app.clone();
        let main_label = fallback_label.clone();
        let _ = fallback_app.run_on_main_thread(move || {
            if !take_pending_if_matching(&main_label, pending_gen) {
                return;
            }
            if let Some(win) = main_app.get_webview_window(&main_label) {
                reveal_window_now(&win);
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utility_window_whitelist_accepts_only_known_labels() {
        assert!(is_utility_window_label(SETTINGS_WINDOW_LABEL));
        assert!(is_utility_window_label(CHEATSHEET_WINDOW_LABEL));
        assert!(is_utility_window_label(UPDATER_WINDOW_LABEL));
        assert!(is_utility_window_label(RECOVERY_WINDOW_LABEL));
        assert!(!is_utility_window_label("note-win-1"));
        assert!(!is_utility_window_label("tray-menu"));
    }

    #[test]
    fn pending_reveal_tracks_generations_without_stale_timer_interference() {
        let gen1 = mark_pending(SETTINGS_WINDOW_LABEL);
        assert!(gen1 > 0);
        assert!(is_pending(SETTINGS_WINDOW_LABEL));
        assert!(is_pending_gen(SETTINGS_WINDOW_LABEL, gen1));

        // Simulate window reopen replacing generation before old timer fires.
        let gen2 = mark_pending(SETTINGS_WINDOW_LABEL);
        assert!(gen2 > gen1);
        assert!(!take_pending_if_matching(SETTINGS_WINDOW_LABEL, gen1));
        assert!(is_pending_gen(SETTINGS_WINDOW_LABEL, gen2));

        assert!(take_pending_if_matching(SETTINGS_WINDOW_LABEL, gen2));
        assert!(!is_pending(SETTINGS_WINDOW_LABEL));
        assert!(!clear_pending(SETTINGS_WINDOW_LABEL));
    }
}
