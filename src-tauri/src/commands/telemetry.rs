use tauri::{AppHandle, Manager, State, WebviewWindow};

use crate::settings::{SettingsManager, SettingsSnapshot};
use crate::telemetry::{FrontendTelemetryEvent, TelemetryManager};

use super::ensure_privileged_window;

#[tauri::command]
pub async fn set_telemetry_enabled(
    app: AppHandle,
    window: WebviewWindow,
    manager: State<'_, SettingsManager>,
    enabled: bool,
) -> Result<SettingsSnapshot, String> {
    ensure_privileged_window(&window)?;
    let snapshot = manager.set_telemetry_enabled(&app, enabled)?;
    if let Some(telemetry) = app.try_state::<TelemetryManager>() {
        telemetry.set_enabled(enabled);
    }
    if !enabled {
        if let Some(sync) = app.try_state::<crate::sync::SyncManager>() {
            sync.on_telemetry_disabled();
        }
    }
    Ok(snapshot)
}

#[tauri::command]
pub async fn record_telemetry_event(
    app: AppHandle,
    telemetry: State<'_, TelemetryManager>,
    event: FrontendTelemetryEvent,
) -> Result<(), String> {
    telemetry.record_frontend_event(&app, event)
}
