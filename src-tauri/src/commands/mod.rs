use std::collections::HashMap;
use std::sync::Mutex;

use daynote_core::NoteStore;
use tauri::WebviewWindow;

pub mod document;
pub mod feedback;
pub mod note;
pub mod settings;
pub mod sync;
pub mod tab;
pub mod telemetry;
pub mod window;

pub use document::*;
pub use feedback::*;
pub use note::*;
pub use settings::*;
pub use sync::*;
pub use tab::*;
pub use telemetry::*;
pub use window::*;

pub struct AppState {
    pub store: Mutex<NoteStore>,
    pub buffer_save_seqs: Mutex<HashMap<String, HashMap<String, u64>>>,
}

pub(super) fn is_privileged_window_label(label: &str) -> bool {
    matches!(
        label,
        crate::settings::SETTINGS_WINDOW_LABEL | crate::tray::TRAY_MENU_LABEL | "tray"
    )
}

pub(super) fn is_recovery_window_label(label: &str) -> bool {
    label == crate::recovery::RECOVERY_WINDOW_LABEL
}

pub(super) fn ensure_privileged_window(window: &WebviewWindow) -> Result<(), String> {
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

pub(super) fn ensure_recovery_window(window: &WebviewWindow) -> Result<(), String> {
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

#[cfg(test)]
mod tests {
    use super::*;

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
}
