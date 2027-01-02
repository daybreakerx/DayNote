use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use daynote_core::NoteColor;
use serde::Serialize;

use crate::settings::ShortcutConfig;

const TRAY_MENU_SHOW_GRACE_MS: u64 = 150;

static TRAY_WINDOW_BUILD_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

pub(super) fn tray_window_build_lock() -> &'static Mutex<()> {
    TRAY_WINDOW_BUILD_LOCK.get_or_init(|| Mutex::new(()))
}

#[derive(Clone, Default)]
pub struct TrayMenuState {
    last_shown_at: Arc<Mutex<Option<Instant>>>,
    blur_gen: Arc<Mutex<u64>>,
    menu_session_gen: Arc<AtomicU64>,
    preview_gen: Arc<AtomicU64>,
    latest_preview: Arc<Mutex<Option<TrayNoteSummary>>>,
}

impl TrayMenuState {
    pub fn new() -> Self {
        Self::default()
    }

    pub(super) fn mark_shown(&self) {
        if let Ok(mut guard) = self.last_shown_at.lock() {
            *guard = Some(Instant::now());
        }
        if let Ok(mut gen) = self.blur_gen.lock() {
            *gen = gen.wrapping_add(1);
        }
        self.bump_session_gen();
    }

    pub(super) fn current_session_gen(&self) -> u64 {
        self.menu_session_gen.load(Ordering::Acquire)
    }

    pub(super) fn bump_session_gen(&self) -> u64 {
        self.preview_gen.fetch_add(1, Ordering::AcqRel);
        self.menu_session_gen
            .fetch_add(1, Ordering::AcqRel)
            .wrapping_add(1)
    }

    pub(super) fn is_session_current(&self, expected: u64) -> bool {
        self.menu_session_gen.load(Ordering::Acquire) == expected
    }

    pub(super) fn next_preview_gen(&self) -> u64 {
        self.preview_gen
            .fetch_add(1, Ordering::AcqRel)
            .wrapping_add(1)
    }

    pub(super) fn is_preview_current(&self, expected: u64) -> bool {
        self.preview_gen.load(Ordering::Acquire) == expected
    }

    pub(super) fn set_latest_preview_if_current(
        &self,
        expected_session: u64,
        expected_preview: u64,
        summary: TrayNoteSummary,
    ) -> bool {
        if !self.is_session_current(expected_session)
            || !self.is_preview_current(expected_preview)
        {
            return false;
        }
        if let Ok(mut guard) = self.latest_preview.lock() {
            if !self.is_session_current(expected_session)
                || !self.is_preview_current(expected_preview)
            {
                return false;
            }
            *guard = Some(summary);
            true
        } else {
            false
        }
    }

    pub(super) fn clear_latest_preview(&self) {
        if let Ok(mut guard) = self.latest_preview.lock() {
            *guard = None;
        }
    }

    pub fn latest_preview(&self) -> Option<TrayNoteSummary> {
        self.latest_preview
            .lock()
            .ok()
            .and_then(|guard| guard.clone())
    }

    pub(super) fn next_blur_gen(&self) -> u64 {
        if let Ok(mut gen) = self.blur_gen.lock() {
            *gen = gen.wrapping_add(1);
            *gen
        } else {
            0
        }
    }

    pub(super) fn is_blur_gen_current(&self, expected: u64) -> bool {
        self.blur_gen
            .lock()
            .map(|gen| *gen == expected)
            .unwrap_or(true)
    }

    pub(super) fn remaining_blur_grace(&self) -> Option<Duration> {
        let shown_at = self.last_shown_at.lock().ok().and_then(|guard| *guard)?;
        let grace = Duration::from_millis(TRAY_MENU_SHOW_GRACE_MS);
        grace.checked_sub(shown_at.elapsed())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum TrayNoteStatus {
    Desktop,
    Docked,
    Hidden,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrayNoteSummary {
    pub id: String,
    pub title: String,
    pub color: NoteColor,
    pub status: TrayNoteStatus,
    pub preview: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HiddenNoteSummary {
    pub id: String,
    pub title: String,
    pub color: NoteColor,
    pub preview: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TraySnapshot {
    pub shortcuts: ShortcutConfig,
    pub visible_count: usize,
    pub hidden_count: usize,
    pub has_update: bool,
    pub update_ready: bool,
    pub notes: Vec<TrayNoteSummary>,
    pub hidden_notes: Vec<HiddenNoteSummary>,
}
