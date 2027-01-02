mod bootstrap;
mod close;
mod lifecycle;
mod registry;

#[cfg(test)]
mod tests;

pub const WINDOW_TABS_CHANGED_EVENT: &str = "daynote://window-tabs-changed";
pub const MERGE_PREVIEW_EVENT: &str = "daynote://merge-preview";
pub const WINDOW_CLOSE_FLUSH_EVENT: &str = "daynote://window-close-flush";

#[allow(unused_imports)]
pub(crate) use bootstrap::is_sticky_note_window_label;
#[allow(unused_imports)]
pub use bootstrap::{
    build_window_tabs_payload, emit_window_tabs_changed, find_preferred_visible_window_label,
    new_window_label, resolve_window_label, webview_window_builder, window_label_for_note,
};
pub use close::{
    ack_window_close_flush, close_all_note_windows, close_all_note_windows_and_wait,
    close_note_window, close_window_by_label, confirm_window_close,
};
pub use lifecycle::{
    focus_or_defer_reveal, merge_windows_into_target, open_group_window, open_note_window,
    restore_visible_windows, reveal_window_once,
};
#[allow(unused_imports)]
pub use registry::{
    MergePreviewPayload, TabSummary, WindowHost, WindowRegistry, WindowTabsPayload,
};
