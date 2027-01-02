use std::time::{SystemTime, UNIX_EPOCH};

use super::types::{
    CheckTrigger, AUTO_CHECK_INTERVAL_SECS, RETRY_BACKOFF_SECS, WAKE_JUMP_THRESHOLD_SECS,
};

pub(super) fn now_wall_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

pub fn retry_backoff_secs(failure_count: u32) -> u64 {
    if failure_count == 0 {
        return RETRY_BACKOFF_SECS[0];
    }
    let idx = (failure_count.saturating_sub(1) as usize).min(RETRY_BACKOFF_SECS.len() - 1);
    RETRY_BACKOFF_SECS[idx]
}

/// Detects whether the host just resumed from sleep/hibernation during a periodic tick.
/// Comparing wall-clock delta against the 180s jump threshold handles both OS sleep modes
/// where monotonic timers pause and modes where timers catch up after resume.
pub fn detect_wake_from_sleep(wall_delta_secs: i64, _mono_delta_secs: u64) -> bool {
    wall_delta_secs >= WAKE_JUMP_THRESHOLD_SECS as i64
}

#[derive(Debug, Clone)]
pub struct AutoCheckScheduler {
    started_at_wall_secs: i64,
    last_tick_wall_secs: i64,
    last_tick_mono_secs: u64,
    last_check_wall_secs: Option<i64>,
    consecutive_network_failures: u32,
    next_retry_at_wall_secs: Option<i64>,
}

impl AutoCheckScheduler {
    pub fn new(now_wall_secs: i64, now_mono_secs: u64) -> Self {
        Self {
            started_at_wall_secs: now_wall_secs,
            last_tick_wall_secs: now_wall_secs,
            last_tick_mono_secs: now_mono_secs,
            last_check_wall_secs: None,
            consecutive_network_failures: 0,
            next_retry_at_wall_secs: None,
        }
    }

    pub fn record_check_outcome(
        &mut self,
        now_wall_secs: i64,
        succeeded: bool,
        is_network_err: bool,
    ) {
        self.last_check_wall_secs = Some(now_wall_secs);
        if succeeded {
            self.consecutive_network_failures = 0;
            self.next_retry_at_wall_secs = None;
        } else if is_network_err {
            self.consecutive_network_failures = self.consecutive_network_failures.saturating_add(1);
            let delay = retry_backoff_secs(self.consecutive_network_failures);
            self.next_retry_at_wall_secs = Some(now_wall_secs.saturating_add(delay as i64));
        } else {
            self.consecutive_network_failures = 0;
            self.next_retry_at_wall_secs = None;
        }
    }

    pub fn evaluate_tick(
        &mut self,
        now_wall_secs: i64,
        now_mono_secs: u64,
        auto_check_enabled: bool,
    ) -> Option<CheckTrigger> {
        let wall_delta = now_wall_secs.saturating_sub(self.last_tick_wall_secs);
        let mono_delta = now_mono_secs.saturating_sub(self.last_tick_mono_secs);
        self.last_tick_wall_secs = now_wall_secs;
        self.last_tick_mono_secs = now_mono_secs;

        if !auto_check_enabled {
            return None;
        }

        // Guard against manual system clock rollback so future checks are never stalled.
        if let Some(last) = self.last_check_wall_secs {
            if now_wall_secs < last {
                self.last_check_wall_secs = Some(now_wall_secs);
                if self.consecutive_network_failures > 0 {
                    let delay = retry_backoff_secs(self.consecutive_network_failures);
                    self.next_retry_at_wall_secs =
                        Some(now_wall_secs.saturating_add(delay as i64));
                }
            }
        } else if now_wall_secs < self.started_at_wall_secs {
            self.started_at_wall_secs = now_wall_secs;
        }

        let woke_from_sleep = detect_wake_from_sleep(wall_delta, mono_delta);
        let reference_wall = self
            .last_check_wall_secs
            .unwrap_or(self.started_at_wall_secs);
        let elapsed_since_last = now_wall_secs.saturating_sub(reference_wall);
        let interval_elapsed = elapsed_since_last >= AUTO_CHECK_INTERVAL_SECS as i64;
        let had_network_failure = self.consecutive_network_failures > 0;

        if woke_from_sleep && (interval_elapsed || had_network_failure) {
            return Some(CheckTrigger::WakeFromSleep);
        }

        if had_network_failure {
            if self
                .next_retry_at_wall_secs
                .is_some_and(|due| now_wall_secs >= due)
            {
                return Some(CheckTrigger::NetworkRecovery);
            }
            return None;
        }

        if interval_elapsed {
            return Some(CheckTrigger::Periodic);
        }

        None
    }
}
