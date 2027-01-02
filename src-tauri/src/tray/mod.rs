mod actions;
mod layout;
mod state;
mod windows;

#[cfg(test)]
mod tests;

pub const TRAY_MENU_LABEL: &str = "tray-menu";
pub const TRAY_PREVIEW_LABEL: &str = "tray-preview";
pub const TRAY_REFRESH_EVENT: &str = "daynote://tray-refresh";
pub const TRAY_PREVIEW_EVENT: &str = "daynote://tray-preview";

pub const TRAY_MENU_WIDTH: f64 = 308.0;
pub const TRAY_MENU_BASE_HEIGHT: f64 = 300.0;
pub const TRAY_MENU_MAX_HEIGHT: f64 = 510.0;

pub const TRAY_PREVIEW_WIDTH: f64 = 264.0;
pub const TRAY_PREVIEW_HEIGHT: f64 = 216.0;

pub use actions::{
    focus_note_blocking, hide_all_notes, hide_all_notes_blocking, hide_note_from_tray_blocking,
    restore_note_blocking, show_all_notes, show_all_notes_blocking,
};
#[allow(unused_imports)]
pub use layout::{
    build_preview, compute_tray_menu_height, compute_tray_menu_position,
    compute_tray_menu_position_with_pad, compute_tray_preview_position,
    compute_tray_preview_position_with_pad, resolve_tray_note_status,
};
#[allow(unused_imports)]
pub use state::{
    HiddenNoteSummary, TrayMenuState, TrayNoteStatus, TrayNoteSummary, TraySnapshot,
};
#[allow(unused_imports)]
pub use windows::{
    build_tray_snapshot, emit_tray_refresh, ensure_tray_menu_window, ensure_tray_preview_window,
    handle_tray_menu_blur, hide_tray_menu, hide_tray_menu_and_wait, hide_tray_preview,
    prewarm_tray_menu_blocking, refresh_tray_tooltip, remove_tray_icon, setup_tray,
    show_tray_preview_blocking, toggle_tray_menu,
};
