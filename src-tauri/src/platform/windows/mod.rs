mod dock_handle;
mod ffi;
mod file_assoc;
mod native_tooltip;
mod shell;
mod window_style;

pub use dock_handle::{
    clear_all_dock_handles, ensure_dock_handle_topmost, remove_dock_handle,
    show_or_update_dock_handle,
};
pub use file_assoc::{
    get_markdown_file_assoc_status, register_markdown_file_association,
    set_default_markdown_handler,
};
pub use native_tooltip::{
    destroy_native_tooltip, hide_native_tooltip, hide_native_tooltip_for_owner, show_native_tooltip,
};
pub use shell::{
    atomic_replace_file, detect_system_language_is_chinese, is_packaged_msix, open_external_url,
    open_microsoft_store_page, open_microsoft_store_review, open_path,
    open_system_default_apps_settings, open_system_startup_settings, reveal_file_in_folder,
    set_hidden_file_attribute, show_fatal_error_dialog,
};
pub use window_style::{
    apply_rounded_window_corners, apply_sticky_window_style, apply_tool_window_style,
    ensure_window_topmost_no_activate, hide_window, is_fullscreen_app_active,
    is_primary_mouse_down, is_shift_key_down, os_version_string, raise_window_topmost_sync,
    set_window_no_activate, show_topmost_window_no_activate_sync, show_window_no_activate,
    show_window_no_activate_sync, uses_css_rounded_frame,
};
