use tauri::AppHandle;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
use tauri::window::Color;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
use tauri::{Manager, WebviewUrl};

#[cfg(all(not(any(target_os = "android", target_os = "ios")), not(debug_assertions)))]
use super::manager::UpdaterManager;
#[cfg(all(not(any(target_os = "android", target_os = "ios")), not(debug_assertions)))]
use super::types::{CheckTrigger, SCHEDULER_TICK_SECS, STARTUP_CHECK_DELAY_SECS};
#[cfg(not(any(target_os = "android", target_os = "ios")))]
use super::types::UPDATER_WINDOW_LABEL;

#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub fn open_updater_window(app: &AppHandle) -> Result<(), String> {
    if let Some(window) = app.get_webview_window(UPDATER_WINDOW_LABEL) {
        crate::utility_reveal::focus_existing_utility_window(&window);
        return Ok(());
    }
    crate::utility_reveal::clear_pending(UPDATER_WINDOW_LABEL);

    let win10_frame = crate::platform::uses_css_rounded_frame();
    let pad = if win10_frame {
        crate::platform::WIN10_POPUP_SHADOW_PAD
    } else {
        0.0
    };
    let url = if win10_frame {
        "index.html?view=updater&frame=win10"
    } else {
        "index.html?view=updater"
    };

    let pending_gen = crate::utility_reveal::mark_pending(UPDATER_WINDOW_LABEL);
    let mut builder = crate::windows::webview_window_builder(
        app,
        UPDATER_WINDOW_LABEL,
        WebviewUrl::App(url.into()),
    )
    .title(crate::i18n::updater_window_title(
        crate::i18n::current_language(),
    ))
    .visible(false)
    .inner_size(384.0 + 2.0 * pad, 340.0 + 2.0 * pad)
    .decorations(false)
    .resizable(false)
    .maximizable(false)
    .minimizable(false)
    .always_on_top(true)
    .center();
    builder = if win10_frame {
        builder
            .transparent(true)
            .shadow(false)
            .background_color(Color(0, 0, 0, 0))
    } else {
        builder
            .shadow(true)
            .background_color(Color(0xFC, 0xF6, 0xCE, 0xFF))
    };
    let window = match builder.build() {
        Ok(win) => win,
        Err(error) => {
            crate::utility_reveal::clear_pending(UPDATER_WINDOW_LABEL);
            return Err(error.to_string());
        }
    };

    if !win10_frame {
        crate::platform::apply_rounded_window_corners(&window);
    }
    crate::utility_reveal::attach_and_schedule_fallback(app, &window, pending_gen);
    Ok(())
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub fn close_updater_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(UPDATER_WINDOW_LABEL) {
        let _ = window.close();
    }
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub fn schedule_startup_check(app: AppHandle) {
    if crate::platform::is_packaged_msix() {
        return;
    }
    tauri::async_runtime::spawn(async move {
        #[cfg(not(debug_assertions))]
        {
            tokio::time::sleep(std::time::Duration::from_secs(STARTUP_CHECK_DELAY_SECS)).await;

            let auto_enabled = app
                .try_state::<crate::settings::SettingsManager>()
                .map(|m| m.auto_check_updates())
                .unwrap_or(true);
            if auto_enabled {
                let manager = app.state::<UpdaterManager>();
                let _ = manager.check_for_updates(&app, CheckTrigger::Startup).await;
            }

            let mut interval =
                tokio::time::interval(std::time::Duration::from_secs(SCHEDULER_TICK_SECS));
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            // Consume the immediate first tick.
            interval.tick().await;

            loop {
                interval.tick().await;
                if crate::platform::is_packaged_msix() {
                    break;
                }
                if app
                    .try_state::<crate::sync::SyncManager>()
                    .is_some_and(|sync| sync.is_exiting())
                {
                    break;
                }
                let auto_enabled = app
                    .try_state::<crate::settings::SettingsManager>()
                    .map(|m| m.auto_check_updates())
                    .unwrap_or(true);
                let manager = app.state::<UpdaterManager>();
                if let Some(trigger) = manager.poll_scheduler_tick(auto_enabled) {
                    let _ = manager.check_for_updates(&app, trigger).await;
                }
            }
        }
        #[cfg(debug_assertions)]
        {
            let _ = &app;
        }
    });
}

#[cfg(any(target_os = "android", target_os = "ios"))]
pub fn open_updater_window(_app: &AppHandle) -> Result<(), String> {
    Err(crate::i18n::pick(
        "当前平台不支持应用内更新",
        "In-app updates are not supported on this platform",
    )
    .to_string())
}

#[cfg(any(target_os = "android", target_os = "ios"))]
pub fn close_updater_window(_app: &AppHandle) {}

#[cfg(any(target_os = "android", target_os = "ios"))]
pub fn schedule_startup_check(_app: AppHandle) {}
