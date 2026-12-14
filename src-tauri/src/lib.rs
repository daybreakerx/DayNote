mod commands;
mod dock;
mod platform;
mod updater;
mod windows;

use std::path::PathBuf;
use std::sync::Mutex;

use daynote_core::{CreateNoteInput, NoteStore};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, RunEvent};

use crate::commands::AppState;
use crate::dock::DockManager;
use crate::windows::open_note_window;

fn resolve_notes_dir(app: &AppHandle) -> PathBuf {
    if let Ok(custom) = std::env::var("DAYNOTE_DIR") {
        if !custom.trim().is_empty() {
            return PathBuf::from(custom);
        }
    }
    app.path()
        .app_data_dir()
        .unwrap_or_else(|_| PathBuf::from("."))
        .join("notes")
}

/// Spawns a new note off the Win32 main UI thread so tray/shortcut callbacks never
/// deadlock WebView2 window creation (`wry#583`).
fn spawn_new_note(app: &AppHandle) {
    let app_handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let note = {
            let state = app_handle.state::<AppState>();
            let Ok(store) = state.store.lock() else {
                return;
            };
            let count = store.list_notes().map(|n| n.len()).unwrap_or(0) as f64;
            let offset = (count % 8.0) * 28.0;
            store
                .create_note(Some(CreateNoteInput {
                    x: Some(120.0 + offset),
                    y: Some(120.0 + offset),
                    ..Default::default()
                }))
                .ok()
        };
        if let Some(note) = note {
            let _ = open_note_window(&app_handle, &note);
        }
    });
}

/// Restores all visible notes and expands docked notes off the main UI thread.
fn show_all_notes(app: &AppHandle) {
    let app_handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let notes = {
            let state = app_handle.state::<AppState>();
            let Ok(store) = state.store.lock() else {
                return;
            };
            store.ensure_welcome_note().unwrap_or_default()
        };
        for note in notes {
            if note.meta.visible {
                let _ = open_note_window(&app_handle, &note);
            }
        }
        let dock = app_handle.state::<DockManager>();
        dock.expand_all_docked(&app_handle);
    });
}

fn setup_tray(app: &AppHandle) -> tauri::Result<()> {
    let new_item = MenuItem::with_id(app, "new_note", "新建便签 (Ctrl+Alt+N)", true, None::<&str>)?;
    let show_item = MenuItem::with_id(app, "show_all", "显示全部便签 (Ctrl+Alt+S)", true, None::<&str>)?;
    let check_updates_item = MenuItem::with_id(app, "check_updates", "检查更新", true, None::<&str>)?;
    let quit_item = MenuItem::with_id(app, "quit", "退出 DayNote", true, None::<&str>)?;
    let menu = Menu::with_items(
        app,
        &[&new_item, &show_item, &check_updates_item, &quit_item],
    )?;

    TrayIconBuilder::new()
        .icon(tauri::include_image!("icons/32x32.png"))
        .menu(&menu)
        .tooltip("DayNote 便签")
        .on_menu_event(|app, event| match event.id.as_ref() {
            "new_note" => spawn_new_note(app),
            "show_all" => show_all_notes(app),
            "check_updates" => {
                let app_handle = app.clone();
                tauri::async_runtime::spawn(async move {
                    let window_handle = app_handle.clone();
                    let _ = tauri::async_runtime::spawn_blocking(move || {
                        let _ = updater::open_updater_window(&window_handle);
                    })
                    .await;
                    let manager = app_handle.state::<updater::UpdaterManager>();
                    let _ = manager.check_for_updates(&app_handle, false).await;
                });
            }
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_all_notes(tray.app_handle());
            }
        })
        .build(app)?;
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default();

    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    let builder = builder.plugin(
        tauri_plugin_global_shortcut::Builder::new()
            .with_handler(|app, shortcut, event| {
                if event.state == tauri_plugin_global_shortcut::ShortcutState::Pressed {
                    match shortcut.key {
                        tauri_plugin_global_shortcut::Code::KeyS => show_all_notes(app),
                        _ => spawn_new_note(app),
                    }
                }
            })
            .build(),
    );
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    let builder = builder.plugin(tauri_plugin_updater::Builder::new().build());

    let app = builder
        .setup(|app| {
            let notes_dir = resolve_notes_dir(app.handle());
            let store = NoteStore::new(notes_dir).map_err(|e| e.to_string())?;
            let notes = store.ensure_welcome_note().map_err(|e| e.to_string())?;

            let dock_manager = DockManager::new();
            app.manage(AppState {
                store: Mutex::new(store),
            });
            app.manage(dock_manager.clone());
            app.manage(updater::UpdaterManager::new(app.handle()));
            updater::schedule_startup_check(app.handle().clone());

            for note in notes {
                if note.meta.visible {
                    let _ = open_note_window(app.handle(), &note);
                }
            }

            dock_manager.start_coordinator(app.handle().clone());

            let _ = setup_tray(app.handle());

            #[cfg(not(any(target_os = "android", target_os = "ios")))]
            {
                use tauri_plugin_global_shortcut::GlobalShortcutExt;
                let _ = app
                    .global_shortcut()
                    .register("CommandOrControl+Alt+N");
                let _ = app
                    .global_shortcut()
                    .register("CommandOrControl+Alt+S");
            }

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::list_notes,
            commands::get_note,
            commands::create_note,
            commands::reveal_note_window,
            commands::patch_note,
            commands::delete_note,
            commands::get_notes_dir,
            commands::set_note_dock,
            commands::toggle_note_dock,
            commands::hide_docked_note,
            commands::notify_note_activity,
            commands::get_dock_state,
            commands::open_external_url,
            commands::get_update_status,
            commands::check_for_updates,
            commands::install_available_update,
            commands::close_updater_window,
        ])
        .build(tauri::generate_context!())
        .expect("error while building DayNote");

    // Keep DayNote resident in the system tray when the last sticky note window closes.
    app.run(|_app_handle, event| {
        if let RunEvent::ExitRequested { api, code, .. } = event {
            if code.is_none() {
                api.prevent_exit();
            }
        }
    });
}
