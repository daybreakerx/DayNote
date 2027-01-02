mod cheatsheet;
mod commands;
mod dock;
mod document;
mod i18n;
mod note_popup;
mod platform;
mod recovery;
mod runtime_env;
mod settings;
mod sync;
mod telemetry;
mod tray;
mod updater;
mod utility_reveal;
mod watcher;
mod windows;

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use daynote_core::NoteStore;
use tauri::{AppHandle, Manager, RunEvent};

use crate::commands::AppState;
use crate::dock::DockManager;
use crate::document::DocumentManager;
use crate::settings::ShortcutAction;
use crate::windows::{restore_visible_windows, WindowRegistry};

/// Tracks whether the sticky-note resident subsystem (tray, shortcuts, note windows, sync, watcher)
/// has been initialized. Cold-launching DayNote with `.md` file arguments stays in lightweight
/// document-only mode until either all document windows close (clean exit) or DayNote is launched
/// normally without file arguments (promoting seamlessly into sticky-note mode).
pub(crate) struct StickySubsystemState {
    started: Mutex<bool>,
}

impl StickySubsystemState {
    fn new() -> Self {
        Self {
            started: Mutex::new(false),
        }
    }

    pub(crate) fn is_started(&self) -> bool {
        self.started.lock().map(|g| *g).unwrap_or(false)
    }
}

/// Captures launch requests forwarded via `tauri_plugin_single_instance` while an exiting
/// process is still running its bounded quit flush so the user's quick relaunch is replayed
/// cleanly once the single-instance lock is released in `RunEvent::Exit`.
pub(crate) struct PendingExitRelaunch {
    args: Mutex<Option<Vec<OsString>>>,
}

impl PendingExitRelaunch {
    fn new() -> Self {
        Self {
            args: Mutex::new(None),
        }
    }

    pub(crate) fn record(&self, files: Vec<PathBuf>) {
        let Ok(mut guard) = self.args.lock() else {
            return;
        };
        let entry = guard.get_or_insert_with(Vec::new);
        for file in files {
            let os = file.into_os_string();
            if !entry.iter().any(|existing| existing == &os) {
                entry.push(os);
            }
        }
    }

    pub(crate) fn take(&self) -> Option<Vec<OsString>> {
        self.args.lock().ok().and_then(|mut guard| guard.take())
    }
}

/// Ensures the sticky-note resident subsystem is started (idempotent). Returns `true` if this call
/// performed the initial startup, or `false` if it was already running.
pub(crate) fn ensure_sticky_subsystem_started(app: &AppHandle) -> bool {
    let sticky_state = app.state::<StickySubsystemState>();
    let should_start = {
        let Ok(mut started) = sticky_state.started.lock() else {
            return false;
        };
        if *started {
            false
        } else {
            *started = true;
            true
        }
    };
    if !should_start {
        return false;
    }

    {
        let state = app.state::<AppState>();
        if let Ok(store) = state.store.lock() {
            let _ = store.ensure_welcome_note_with_locale(i18n::is_en());
            let watcher_dir = store.notes_dir().to_path_buf();
            drop(store);
            if let Ok(watcher) = watcher::NotesWatcher::new(app, watcher_dir) {
                app.manage(watcher);
            }
        };
    }

    if let Err(error) = tray::setup_tray(app) {
        eprintln!("DayNote failed to initialize tray icon: {error}");
    }
    app.state::<settings::SettingsManager>()
        .ensure_default_autostart(app);
    settings::register_configured_shortcuts(app);

    let dock_manager = app.state::<DockManager>().inner().clone();
    dock_manager.start_coordinator(app.clone());

    let sync_manager = app.state::<sync::SyncManager>();
    sync_manager.start_background_tasks(app.clone());
    updater::schedule_startup_check(app.clone());

    // Restore visible groups & notes first, then prewarm hidden tray windows sequentially on the
    // same blocking worker so cold start never hammers the Win32 main thread with concurrent
    // WebView2 creations.
    let startup_handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _ = restore_visible_windows(&startup_handle);
        tray::prewarm_tray_menu_blocking(&startup_handle);
        note_popup::prewarm_note_popup_blocking(&startup_handle);

        // First-install one-time staggered Account onboarding window (never disturbs existing users
        // or logged-in accounts).
        let is_logged_in = startup_handle
            .try_state::<sync::SyncManager>()
            .is_some_and(|s| s.is_logged_in());
        let should_open_onboarding = !is_logged_in
            && startup_handle
                .try_state::<settings::SettingsManager>()
                .is_some_and(|m| m.claim_onboarding_account_launch());
        if should_open_onboarding {
            let onboarding_handle = startup_handle.clone();
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(650));
                let _ = settings::open_settings_window_onboarding(&onboarding_handle);
            });
        }
    });

    true
}

/// Spawns a brand-new note off the Win32 main UI thread so tray/shortcut callbacks never
/// deadlock WebView2 window creation (`wry#583`).
pub(crate) fn spawn_new_note(app: &AppHandle) {
    let app_handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _ = commands::create_note_and_open(&app_handle, None);
    });
}

fn handle_shortcut_action(app: &AppHandle, action: ShortcutAction) {
    telemetry::record_event(
        app,
        telemetry::TelemetryEvent::GlobalShortcutTriggered(
            telemetry::GlobalShortcutTriggeredProps {
                action: telemetry::GlobalShortcutAction::from(action),
            },
        ),
    );
    match action {
        ShortcutAction::NewNote => spawn_new_note(app),
        ShortcutAction::ShowAll => tray::show_all_notes(app),
        ShortcutAction::HideAll => tray::hide_all_notes(app),
        ShortcutAction::CheatSheet => cheatsheet::open_cheatsheet_window_async(app),
    }
}

fn has_autostart_flag<I>(args: I) -> bool
where
    I: IntoIterator<Item = OsString>,
{
    args.into_iter().skip(1).any(|arg| {
        arg.to_str()
            .map(|s| s.eq_ignore_ascii_case("--autostart") || s.eq_ignore_ascii_case("--hidden"))
            .unwrap_or(false)
    })
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn should_skip_single_instance_for(is_debug: bool, has_profile_dir: bool) -> bool {
    is_debug || has_profile_dir
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn should_skip_single_instance() -> bool {
    should_skip_single_instance_for(
        cfg!(debug_assertions),
        runtime_env::env_profile_dir().is_some(),
    )
}

fn should_skip_file_association_registration_for(has_profile_dir: bool) -> bool {
    has_profile_dir
}

fn should_skip_file_association_registration() -> bool {
    should_skip_file_association_registration_for(runtime_env::env_profile_dir().is_some())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let current_version = env!("CARGO_PKG_VERSION").to_string();
    let early_config_dir = recovery::resolve_early_config_dir();
    recovery::install_panic_hook(early_config_dir.clone(), current_version.clone());

    let cli_safe_mode = recovery::has_safe_mode_flag(std::env::args_os());
    let shift_held = !cfg!(debug_assertions) && platform::is_shift_key_down();
    let boot_decision = recovery::evaluate_startup_boot_guard(
        &early_config_dir,
        &current_version,
        cli_safe_mode,
        shift_held,
    );

    let builder = tauri::Builder::default();

    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    let mut builder = builder;

    // Skip single-instance lock in debug/dev builds or isolated DAYNOTE_PROFILE_DIR sessions
    // so `pnpm tauri dev` (`start.cmd`) and automated E2E runs can coexist with a resident build.
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    if !should_skip_single_instance() {
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, argv, cwd| {
            if app
                .try_state::<recovery::RecoveryState>()
                .is_some_and(|r| r.is_active())
            {
                let _ = recovery::open_recovery_window(app);
                return;
            }
            let cwd_path = (!cwd.trim().is_empty()).then(|| Path::new(&cwd));
            let files = document::extract_markdown_file_args(argv.iter(), cwd_path);
            if runtime_env::is_app_exiting(app) {
                if let Some(relaunch) = app.try_state::<PendingExitRelaunch>() {
                    relaunch.record(files);
                }
                return;
            }
            if !files.is_empty() {
                let app_handle = app.clone();
                tauri::async_runtime::spawn_blocking(move || {
                    for file in files {
                        let _ = document::open_document_window(
                            &app_handle,
                            file,
                            telemetry::DocumentOpenSource::CliFileAssoc,
                        );
                    }
                });
            } else {
                let newly_started = ensure_sticky_subsystem_started(app);
                if !newly_started {
                    tray::show_all_notes(app);
                }
            }
        }));
    }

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

    let setup_boot_decision = boot_decision.clone();
    let app = match builder
        .setup(move |app| {
            let handle = app.handle().clone();
            let settings_manager = settings::SettingsManager::new(&handle);
            let config_dir = settings_manager.config_dir();
            let notes_dir = settings_manager.resolve_notes_dir();
            let app_version = handle.package_info().version.to_string();

            let initial_hide_mode = settings_manager.dock_hide_mode();
            let initial_strip_width = settings_manager.dock_strip_width() as f64;
            let initial_peek_width = settings_manager.dock_peek_width() as f64;
            let initial_handle_length = settings_manager.dock_handle_length() as f64;
            let initial_telemetry_enabled = settings_manager.telemetry_enabled();
            let has_corrupt_settings_notice =
                settings_manager.snapshot(&handle).corrupt_settings_notice.is_some();

            let telemetry_manager = telemetry::TelemetryManager::new(
                config_dir.clone(),
                initial_telemetry_enabled,
                app_version.clone(),
            );
            let telemetry_enabled_flag = telemetry_manager.enabled_flag();

            app.manage(settings_manager);
            app.manage(telemetry_manager);
            app.manage(updater::UpdaterManager::new(&handle));
            app.manage(recovery::RecoveryState::new(
                &setup_boot_decision,
                app_version.clone(),
                config_dir.clone(),
                notes_dir.clone(),
                platform::is_packaged_msix(),
            ));

            if setup_boot_decision.safe_mode {
                let telemetry_state = handle.state::<telemetry::TelemetryManager>();
                if let Some(safe_ctx) =
                    telemetry_state.build_context_for_app(&handle, Some(None))
                {
                    if let Some(ref prev) = setup_boot_decision.previous_boot {
                        telemetry_state.consume_previous_boot(prev, safe_ctx.clone());
                    }
                    telemetry_state.record_with_context(
                        safe_ctx,
                        telemetry::TelemetryEvent::AppLaunch(telemetry::AppLaunchProps {
                            launch_mode: telemetry::LaunchMode::SafeMode,
                            safe_mode_reason: setup_boot_decision
                                .reason
                                .map(telemetry::SafeModeReason::from),
                            note_count_bucket: None,
                            has_docked_notes: None,
                        }),
                    );
                    if telemetry_state.is_enabled() {
                        telemetry_state
                            .spawn_fire_and_forget_flush(std::time::Duration::from_secs(5));
                    }
                }
                recovery::open_recovery_window(&handle)?;
                return Ok(());
            }

            let store = NoteStore::new(notes_dir).map_err(|e| e.to_string())?;
            let (note_count_bucket, has_docked_notes) = match store.list_notes() {
                Ok(notes) => {
                    let count = notes.len();
                    let docked_single = notes.iter().any(|n| n.meta.dock_edge.is_some());
                    let docked_group = store
                        .list_tab_groups()
                        .map(|groups| groups.iter().any(|g| g.dock_edge.is_some()))
                        .unwrap_or(false);
                    (
                        Some(telemetry::NoteCountBucket::from_count(count)),
                        Some(docked_single || docked_group),
                    )
                }
                Err(_) => (None, None),
            };
            app.manage(AppState {
                store: Mutex::new(store),
                buffer_save_seqs: Mutex::new(std::collections::HashMap::new()),
            });
            app.manage(WindowRegistry::new());
            app.manage(DocumentManager::new());
            app.manage(StickySubsystemState::new());
            app.manage(PendingExitRelaunch::new());
            let dock_manager = DockManager::with_dock_settings(
                initial_hide_mode,
                initial_strip_width,
                initial_peek_width,
                initial_handle_length,
            );
            app.manage(dock_manager);
            app.manage(sync::SyncManager::new(&handle, telemetry_enabled_flag));
            app.manage(tray::TrayMenuState::new());
            app.manage(note_popup::NotePopupManager::new());
            app.manage(cheatsheet::LastFocusedNoteState::new());

            // Reset boot-guard crash counter once the app sustains 15s of healthy uptime.
            let healthy_config_dir = config_dir;
            let healthy_version = app_version;
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_secs(
                    recovery::HEALTHY_UPTIME_SECS,
                ));
                recovery::mark_boot_healthy(&healthy_config_dir, &healthy_version);
            });

            // Ensure Windows per-user Markdown handler ProgID stays registered on NSIS installs
            // without blocking the main setup thread. Always skip under DAYNOTE_PROFILE_DIR so
            // isolated test binaries never clobber the user's HKCU file association.
            if !should_skip_file_association_registration() {
                std::thread::spawn(|| {
                    let _ = platform::register_markdown_file_association();
                });
            }

            let startup_files = document::extract_markdown_file_args(
                std::env::args_os(),
                std::env::current_dir().ok().as_deref(),
            );
            let launch_mode = if !startup_files.is_empty() {
                telemetry::LaunchMode::DocumentOnly
            } else if has_autostart_flag(std::env::args_os()) {
                telemetry::LaunchMode::Autostart
            } else {
                telemetry::LaunchMode::Normal
            };
            {
                let telemetry_state = handle.state::<telemetry::TelemetryManager>();
                if let Some(launch_ctx) = telemetry_state.build_context_for_app(&handle, None) {
                    if let Some(ref prev) = setup_boot_decision.previous_boot {
                        telemetry_state.consume_previous_boot(prev, launch_ctx.clone());
                    }
                    if has_corrupt_settings_notice {
                        telemetry_state.record_with_context(
                            launch_ctx.clone(),
                            telemetry::TelemetryEvent::ErrorOccurred(
                                telemetry::ErrorOccurredProps {
                                    domain: telemetry::ErrorDomain::Storage,
                                    error_code: telemetry::TelemetryErrorCode::StorageParse,
                                },
                            ),
                        );
                    }
                    let launch_edition = launch_ctx.edition;
                    telemetry_state.record_with_context(
                        launch_ctx,
                        telemetry::TelemetryEvent::AppLaunch(telemetry::AppLaunchProps {
                            launch_mode,
                            safe_mode_reason: None,
                            note_count_bucket,
                            has_docked_notes,
                        }),
                    );
                    telemetry_state.mark_active_today(launch_edition, chrono::Utc::now());
                }
                telemetry_state.start_background_tasks(handle.clone());
            }

            if startup_files.is_empty() {
                ensure_sticky_subsystem_started(&handle);
            } else {
                let doc_handle = handle.clone();
                tauri::async_runtime::spawn_blocking(move || {
                    for file in startup_files {
                        let _ = document::open_document_window(
                            &doc_handle,
                            file,
                            telemetry::DocumentOpenSource::CliFileAssoc,
                        );
                    }
                });
            }

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::list_notes,
            commands::list_note_titles,
            commands::get_note,
            commands::create_note,
            commands::reveal_note_window,
            commands::reveal_utility_window,
            commands::show_native_tooltip,
            commands::hide_native_tooltip,
            commands::rename_note,
            commands::patch_note,
            commands::ack_window_close_flush,
            commands::confirm_window_close,
            commands::hide_note,
            commands::delete_note,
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
            commands::download_available_update,
            commands::install_ready_update,
            commands::install_available_update,
            commands::skip_update_version,
            commands::open_updater_window,
            commands::close_updater_window,
            commands::open_store_page,
            commands::open_store_review,
            commands::get_feedback_context,
            commands::submit_feedback,
            commands::get_settings,
            commands::set_auto_check_updates,
            commands::set_auto_download_updates,
            commands::set_receive_beta_updates,
            commands::set_telemetry_enabled,
            commands::record_telemetry_event,
            commands::pick_notes_directory,
            commands::change_notes_directory,
            commands::reset_notes_directory,
            commands::open_notes_directory,
            commands::get_unreadable_files,
            commands::set_autostart_enabled,
            commands::open_system_startup_settings,
            commands::get_markdown_file_assoc_status,
            commands::set_default_markdown_handler,
            commands::open_system_default_apps_settings,
            commands::scan_unreferenced_assets,
            commands::trash_unreferenced_assets,
            commands::reveal_asset_in_folder,
            commands::check_shortcut_availability,
            commands::update_shortcuts,
            commands::update_dock_hide_mode,
            commands::update_dock_strip_width,
            commands::update_dock_peek_width,
            commands::update_dock_handle_length,
            commands::update_default_note_color,
            commands::update_new_note_mode,
            commands::update_document_content_width,
            commands::update_note_font_size,
            commands::update_document_font_size,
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
            commands::tray_get_latest_preview,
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
            commands::dismiss_sync_warnings,
            commands::dismiss_sync_alert,
            commands::show_note_popup,
            commands::hide_note_popup,
            commands::resize_note_popup,
            commands::get_note_popup_state,
            commands::emit_note_popup_action,
            commands::get_mcp_overview,
            commands::set_mcp_enabled,
            commands::dismiss_welcome_cloud_guide,
            commands::get_billing_catalog,
            commands::get_billing_plans,
            commands::create_nowpay_checkout,
            commands::consult_nowpay_entitlement,
            commands::create_alipay_webpay_checkout,
            commands::query_alipay_webpay_order_status,
            commands::close_alipay_webpay_order,
            commands::create_creem_checkout,
            commands::create_creem_portal,
            commands::redeem_code,
            commands::get_document_state,
            commands::save_document_file,
            commands::reload_document_file,
            commands::read_document_image,
            commands::save_document_pasted_image,
            commands::open_document_file,
            commands::reveal_document_in_folder,
            commands::reveal_document_window,
            commands::force_close_document_window,
            commands::report_frontend_error,
            commands::get_recovery_state,
            commands::recovery_open_notes_dir,
            commands::recovery_open_logs_dir,
            commands::recovery_reset_layout,
            commands::recovery_reset_settings,
            commands::recovery_relaunch_normal,
            commands::recovery_quit_app,
        ])
        .build(tauri::generate_context!())
    {
        Ok(app) => app,
        Err(error) => {
            let err_text = error.to_string();
            let crash_log_path = recovery::record_fatal_error(
                &early_config_dir,
                &current_version,
                "tauri_build",
                &err_text,
            );
            let is_zh = platform::detect_system_language_is_chinese();
            let (title, message) =
                recovery::format_fatal_build_error_dialog(is_zh, &err_text, &crash_log_path);
            platform::show_fatal_error_dialog(&title, &message);
            return;
        }
    };

    // Keep DayNote resident in the system tray when the sticky-note subsystem is active.
    // When cold-launched purely with `.md` file args (document-only mode) or in Safe Mode,
    // exit cleanly once the last window closes.
    app.run(|app_handle, event| match event {
        RunEvent::ExitRequested { api, code, .. } => {
            if code.is_none() {
                let in_safe_mode = app_handle
                    .try_state::<recovery::RecoveryState>()
                    .is_some_and(|r| r.is_active());
                if in_safe_mode {
                    return;
                }
                let sticky_started = app_handle
                    .try_state::<StickySubsystemState>()
                    .map(|s| s.is_started())
                    .unwrap_or(false);
                let has_docs = app_handle
                    .try_state::<DocumentManager>()
                    .map(|m| m.has_open_windows())
                    .unwrap_or(false);
                if sticky_started || has_docs {
                    api.prevent_exit();
                }
            }
        }
        RunEvent::Exit => {
            if let Some(recovery_state) = app_handle.try_state::<recovery::RecoveryState>() {
                let should_mark_clean = !recovery_state.is_active()
                    || (recovery_state.reason() != Some(recovery::RecoveryReason::CrashLoop)
                        && recovery_state.consecutive_crashes() == 0);
                if should_mark_clean {
                    recovery::mark_clean_exit(
                        recovery_state.config_dir(),
                        recovery_state.current_version(),
                    );
                }
            }
            note_popup::hide_note_popup(app_handle);
            platform::destroy_native_tooltip();
            platform::clear_all_dock_handles(app_handle);
            if let Some(args) = app_handle
                .try_state::<PendingExitRelaunch>()
                .and_then(|state| state.take())
            {
                #[cfg(not(any(target_os = "android", target_os = "ios")))]
                if !should_skip_single_instance() {
                    tauri_plugin_single_instance::destroy(app_handle);
                }
                if let Ok(exe) = std::env::current_exe() {
                    let _ = std::process::Command::new(exe).args(args).spawn();
                }
            }
        }
        _ => {}
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pending_exit_relaunch_tracks_normal_and_deduped_file_launches() {
        let state = PendingExitRelaunch::new();
        assert_eq!(state.take(), None);

        state.record(Vec::new());
        assert_eq!(state.take(), Some(Vec::new()));
        assert_eq!(state.take(), None);

        let a = PathBuf::from("a.md");
        let b = PathBuf::from("b.md");
        state.record(vec![a.clone()]);
        state.record(vec![a.clone(), b.clone()]);
        state.record(Vec::new());
        assert_eq!(state.take(), Some(vec![a.into_os_string(), b.into_os_string()]));
        assert_eq!(state.take(), None);
    }

    #[test]
    fn profile_dir_guard_skips_single_instance_and_file_association() {
        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        {
            assert!(!should_skip_single_instance_for(false, false));
            assert!(should_skip_single_instance_for(true, false));
            assert!(should_skip_single_instance_for(false, true));
            assert!(should_skip_single_instance_for(true, true));
        }

        assert!(!should_skip_file_association_registration_for(false));
        assert!(should_skip_file_association_registration_for(true));
    }
}
