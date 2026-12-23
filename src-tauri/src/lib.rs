mod cheatsheet;
mod commands;
mod dock;
mod i18n;
mod platform;
mod settings;
mod sync;
mod tray;
mod updater;
mod utility_reveal;
mod watcher;
mod windows;

use std::sync::Mutex;

use daynote_core::NoteStore;
use tauri::{AppHandle, Manager, RunEvent};

use crate::commands::AppState;
use crate::dock::DockManager;
use crate::settings::ShortcutAction;
use crate::windows::{restore_visible_windows, WindowRegistry};

/// Spawns a brand-new note off the Win32 main UI thread so tray/shortcut callbacks never
/// deadlock WebView2 window creation (`wry#583`).
pub(crate) fn spawn_new_note(app: &AppHandle) {
    let app_handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _ = commands::create_note_and_open(&app_handle, None);
    });
}

fn handle_shortcut_action(app: &AppHandle, action: ShortcutAction) {
    match action {
        ShortcutAction::NewNote => spawn_new_note(app),
        ShortcutAction::ShowAll => tray::show_all_notes(app),
        ShortcutAction::HideAll => tray::hide_all_notes(app),
        ShortcutAction::CheatSheet => cheatsheet::open_cheatsheet_window_async(app),
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default();

    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    let builder = builder
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            None,
        ))
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, shortcut, event| {
                    if event.state == tauri_plugin_global_shortcut::ShortcutState::Pressed {
                        let action = app
                            .state::<settings::SettingsManager>()
                            .action_for_shortcut(shortcut);
                        if let Some(action) = action {
                            handle_shortcut_action(app, action);
                        }
                    }
                })
                .build(),
        )
        .plugin(tauri_plugin_updater::Builder::new().build());

    let app = builder
        .setup(|app| {
            let handle = app.handle().clone();
            let settings_manager = settings::SettingsManager::new(&handle);
            let notes_dir = settings_manager.resolve_notes_dir();
            let store = NoteStore::new(notes_dir).map_err(|e| e.to_string())?;
            let _ = store
                .ensure_welcome_note_with_locale(i18n::is_en())
                .map_err(|e| e.to_string())?;

            let initial_hide_mode = settings_manager.dock_hide_mode();
            let initial_strip_width = settings_manager.dock_strip_width() as f64;
            let initial_peek_width = settings_manager.dock_peek_width() as f64;
            let initial_handle_length = settings_manager.dock_handle_length() as f64;
            app.manage(settings_manager);
            app.manage(AppState {
                store: Mutex::new(store),
                buffer_save_seqs: Mutex::new(std::collections::HashMap::new()),
            });
            app.manage(WindowRegistry::new());
            let dock_manager = DockManager::with_dock_settings(
                initial_hide_mode,
                initial_strip_width,
                initial_peek_width,
                initial_handle_length,
            );
            app.manage(dock_manager.clone());
            app.manage(updater::UpdaterManager::new(&handle));
            let sync_manager = sync::SyncManager::new(&handle);
            sync_manager.start_background_tasks(handle.clone());
            app.manage(sync_manager);
            app.manage(tray::TrayMenuState::new());
            app.manage(cheatsheet::LastFocusedNoteState::new());

            let watcher_dir = {
                let state = app.state::<AppState>();
                let store = state.store.lock().map_err(|e| e.to_string())?;
                store.notes_dir().to_path_buf()
            };
            if let Ok(watcher) = watcher::NotesWatcher::new(&handle, watcher_dir) {
                app.manage(watcher);
            }

            if let Err(error) = tray::setup_tray(&handle) {
                eprintln!("DayNote failed to initialize tray icon: {error}");
            }
            tray::prewarm_tray_menu(&handle);

            settings::register_configured_shortcuts(&handle);

            // Restore existing visible groups & notes off the main UI thread with auto_focus_title = false.
            let startup_handle = handle.clone();
            tauri::async_runtime::spawn_blocking(move || {
                let _ = restore_visible_windows(&startup_handle);
            });

            dock_manager.start_coordinator(handle.clone());
            updater::schedule_startup_check(handle.clone());

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::list_notes,
            commands::get_note,
            commands::create_note,
            commands::reveal_note_window,
            commands::reveal_utility_window,
            commands::show_native_tooltip,
            commands::hide_native_tooltip,
            commands::rename_note,
            commands::patch_note,
            commands::confirm_window_close,
            commands::hide_note,
            commands::delete_note,
            commands::get_notes_dir,
            commands::set_note_dock,
            commands::toggle_note_dock,
            commands::toggle_dock_auto_hide_pause,
            commands::hide_docked_note,
            commands::notify_note_activity,
            commands::get_dock_state,
            commands::get_window_state,
            commands::create_tab_in_window,
            commands::switch_window_tab,
            commands::reorder_window_tabs,
            commands::detach_tab_to_window,
            commands::close_tab_in_window,
            commands::hide_window_notes,
            commands::merge_all_into_window,
            commands::patch_window_meta,
            commands::open_external_url,
            commands::get_update_status,
            commands::check_for_updates,
            commands::install_available_update,
            commands::close_updater_window,
            commands::open_store_page,
            commands::get_settings,
            commands::pick_notes_directory,
            commands::change_notes_directory,
            commands::reset_notes_directory,
            commands::open_notes_directory,
            commands::set_autostart_enabled,
            commands::open_system_startup_settings,
            commands::check_shortcut_availability,
            commands::update_shortcuts,
            commands::update_dock_hide_mode,
            commands::update_dock_strip_width,
            commands::update_dock_peek_width,
            commands::update_dock_handle_length,
            commands::update_default_note_color,
            commands::update_new_note_mode,
            commands::set_app_language,
            commands::open_settings_window,
            commands::close_settings_window,
            commands::open_cheatsheet_window,
            commands::close_cheatsheet_window,
            commands::get_cheatsheet_target,
            commands::insert_markdown_into_last_note,
            commands::tray_open_cheatsheet,
            commands::get_tray_snapshot,
            commands::tray_create_note,
            commands::tray_show_all_notes,
            commands::tray_hide_all_notes,
            commands::tray_restore_note,
            commands::tray_focus_note,
            commands::tray_hide_note,
            commands::tray_show_preview,
            commands::tray_hide_preview,
            commands::tray_check_updates,
            commands::tray_quit_app,
            commands::hide_tray_menu,
            commands::open_or_create_note_by_title,
            commands::save_pasted_image,
            commands::read_note_image,
            commands::open_settings_section,
            commands::get_sync_snapshot,
            commands::set_cloud_region,
            commands::start_cloud_login,
            commands::cancel_cloud_login,
            commands::logout_cloud,
            commands::set_cloud_sync_enabled,
            commands::sync_cloud_now,
            commands::flush_cloud_sync_now,
            commands::set_note_editing_dirty,
            commands::dismiss_sync_preflight,
            commands::dismiss_sync_conflicts,
            commands::get_mcp_overview,
            commands::set_mcp_enabled,
        ])
        .build(tauri::generate_context!())
        .expect("error while building DayNote");

    // Keep DayNote resident in the system tray when the last sticky note window closes.
    app.run(|app_handle, event| match event {
        RunEvent::ExitRequested { api, code, .. } => {
            if code.is_none() {
                api.prevent_exit();
            }
        }
        RunEvent::Exit => {
            platform::destroy_native_tooltip();
            platform::clear_all_dock_handles(app_handle);
        }
        _ => {}
    });
}
