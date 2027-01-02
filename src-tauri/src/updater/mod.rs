mod manager;
mod scheduler;
mod types;
mod window;

#[cfg(test)]
mod tests;

pub use manager::UpdaterManager;
#[allow(unused_imports)]
pub use scheduler::{detect_wake_from_sleep, retry_backoff_secs, AutoCheckScheduler};
#[allow(unused_imports)]
pub use types::{
    is_network_error, is_version_skipped, should_auto_popup_for_version, status_has_badge_update,
    status_is_ready_to_install, CheckTrigger, UpdateStatusPayload, AUTO_CHECK_INTERVAL_SECS,
    RETRY_BACKOFF_SECS, SCHEDULER_TICK_SECS, STARTUP_CHECK_DELAY_SECS, UPDATER_STATE_EVENT,
    UPDATER_WINDOW_LABEL, WAKE_JUMP_THRESHOLD_SECS,
};
pub use window::{close_updater_window, open_updater_window, schedule_startup_check};
