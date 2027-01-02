use tauri::window::Color;
use tauri::{AppHandle, Emitter, Manager, WebviewUrl};

use super::types::SETTINGS_WINDOW_LABEL;

fn sanitize_settings_section(section: Option<&str>) -> Option<&'static str> {
    match section.map(str::trim) {
        Some("account") => Some("account"),
        Some("mcp") => Some("mcp"),
        Some("general") => Some("general"),
        Some("note") => Some("note"),
        Some("dock") => Some("dock"),
        Some("keys") => Some("keys"),
        Some("about") => Some("about"),
        _ => None,
    }
}

pub fn open_settings_window(app: &AppHandle) -> Result<(), String> {
    open_settings_window_at(app, None)
}

pub fn open_settings_window_at(
    app: &AppHandle,
    initial_section: Option<&str>,
) -> Result<(), String> {
    open_settings_window_with_offset(app, initial_section, false)
}

/// Opens the Settings window at the Account section in a staggered offset position so the
/// welcome sticky note remains visible alongside it on first install.
pub fn open_settings_window_onboarding(app: &AppHandle) -> Result<(), String> {
    open_settings_window_with_offset(app, Some("account"), true)
}

fn open_settings_window_with_offset(
    app: &AppHandle,
    initial_section: Option<&str>,
    stagger_for_onboarding: bool,
) -> Result<(), String> {
    let section = sanitize_settings_section(initial_section);
    if let Some(window) = app.get_webview_window(SETTINGS_WINDOW_LABEL) {
        crate::utility_reveal::focus_existing_utility_window(&window);
        if let Some(sec) = section {
            let _ = app.emit("daynote://settings-select-section", sec);
        }
        return Ok(());
    }
    crate::utility_reveal::clear_pending(SETTINGS_WINDOW_LABEL);

    let win10_frame = crate::platform::uses_css_rounded_frame();
    let pad = if win10_frame {
        crate::platform::WIN10_POPUP_SHADOW_PAD
    } else {
        0.0
    };
    let mut url = if win10_frame {
        "index.html?view=settings&frame=win10".to_string()
    } else {
        "index.html?view=settings".to_string()
    };
    if let Some(sec) = section {
        url.push_str("&section=");
        url.push_str(sec);
    }
    if stagger_for_onboarding {
        url.push_str("&onboarding=1");
    }

    let pending_gen = crate::utility_reveal::mark_pending(SETTINGS_WINDOW_LABEL);
    let win_w = 720.0 + 2.0 * pad;
    let win_h = 560.0 + 2.0 * pad;
    let mut builder = crate::windows::webview_window_builder(
        app,
        SETTINGS_WINDOW_LABEL,
        WebviewUrl::App(url.into()),
    )
    .title(crate::i18n::settings_window_title(crate::i18n::current_language()))
    .visible(false)
    .inner_size(win_w, win_h)
    .min_inner_size(640.0 + 2.0 * pad, 480.0 + 2.0 * pad)
    .decorations(false)
    .resizable(true)
    .maximizable(false);

    if stagger_for_onboarding {
        let mut positioned = false;
        if let Ok(Some(monitor)) = app.primary_monitor() {
            let scale = monitor.scale_factor();
            let work = monitor.work_area();
            let work_x = work.position.x as f64 / scale;
            let work_y = work.position.y as f64 / scale;
            let work_w = work.size.width as f64 / scale;
            let work_h = work.size.height as f64 / scale;
            // Shift slightly right of center so the default welcome sticky note stays visible on the left.
            let target_x = (work_x + (work_w - win_w) * 0.65)
                .clamp(work_x + 24.0, (work_x + work_w - win_w - 24.0).max(work_x + 24.0));
            let target_y = (work_y + (work_h - win_h) * 0.52)
                .clamp(work_y + 24.0, (work_y + work_h - win_h - 24.0).max(work_y + 24.0));
            builder = builder.position(target_x, target_y);
            positioned = true;
        }
        if !positioned {
            builder = builder.center();
        }
    } else {
        builder = builder.center();
    }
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
            crate::utility_reveal::clear_pending(SETTINGS_WINDOW_LABEL);
            return Err(error.to_string());
        }
    };

    if !win10_frame {
        crate::platform::apply_rounded_window_corners(&window);
    }
    crate::utility_reveal::attach_and_schedule_fallback(app, &window, pending_gen);
    Ok(())
}

pub fn close_settings_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(SETTINGS_WINDOW_LABEL) {
        let _ = window.close();
    }
}
