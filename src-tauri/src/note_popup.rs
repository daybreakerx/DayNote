use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tauri::window::Color;
use tauri::{AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, WebviewUrl, WindowEvent};

use crate::dock::{read_window_and_work_area, DockManager, RectPx};
use crate::platform;
use crate::windows::webview_window_builder;

pub const NOTE_POPUP_LABEL: &str = "note-popup";
pub const NOTE_POPUP_STATE_EVENT: &str = "daynote://note-popup-state";
pub const NOTE_POPUP_ACTION_EVENT: &str = "daynote://note-popup-action";
pub const NOTE_POPUP_CLOSED_EVENT: &str = "daynote://note-popup-closed";

const POPUP_GAP_LOGICAL: f64 = 6.0;
const WORK_AREA_MARGIN_LOGICAL: f64 = 6.0;
const POPUP_SHOW_GRACE_MS: u64 = 150;
const POPUP_BLUR_DEBOUNCE_MS: u64 = 80;

static POPUP_BUILD_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

fn popup_build_lock() -> &'static Mutex<()> {
    POPUP_BUILD_LOCK.get_or_init(|| Mutex::new(()))
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShowNotePopupRequest {
    pub kind: String,
    pub anchor_x: f64,
    pub anchor_y: f64,
    pub anchor_width: f64,
    pub anchor_height: f64,
    pub align: String,
    pub width: f64,
    pub height: f64,
    pub focus: bool,
    pub payload: serde_json::Value,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NotePopupStatePayload {
    pub owner_label: String,
    pub kind: String,
    pub focus: bool,
    pub payload: serde_json::Value,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct NotePopupClosedPayload {
    owner_label: String,
    kind: Option<String>,
}

#[derive(Debug, Clone)]
struct PopupLayoutContext {
    owner_inner_x: i32,
    owner_inner_y: i32,
    owner_inner_h: i32,
    anchor_x: f64,
    anchor_width: f64,
    align: String,
    work_rect: RectPx,
    scale: f64,
    pad: f64,
    card_w: f64,
    card_h: f64,
    active_show_gen: u64,
}

impl PopupLayoutContext {
    fn compute_position(&self) -> (i32, i32) {
        compute_note_popup_position(
            self.owner_inner_x,
            self.owner_inner_y,
            self.owner_inner_h,
            self.anchor_x,
            self.anchor_width,
            self.card_w,
            self.card_h,
            self.pad,
            &self.align,
            self.work_rect,
            self.scale,
        )
    }
}

struct PopupInner {
    owner_label: Option<String>,
    kind: Option<String>,
    focus_mode: bool,
    last_shown_at: Option<Instant>,
    latest_payload: Option<NotePopupStatePayload>,
    layout: Option<PopupLayoutContext>,
}

#[derive(Clone)]
pub struct NotePopupManager {
    inner: Arc<Mutex<PopupInner>>,
    show_gen: Arc<AtomicU64>,
    blur_gen: Arc<AtomicU64>,
}

impl Default for NotePopupManager {
    fn default() -> Self {
        Self::new()
    }
}

impl NotePopupManager {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(Mutex::new(PopupInner {
                owner_label: None,
                kind: None,
                focus_mode: false,
                last_shown_at: None,
                latest_payload: None,
                layout: None,
            })),
            show_gen: Arc::new(AtomicU64::new(0)),
            blur_gen: Arc::new(AtomicU64::new(0)),
        }
    }

    pub fn latest_payload(&self) -> Option<NotePopupStatePayload> {
        self.inner
            .lock()
            .ok()
            .and_then(|g| g.latest_payload.clone())
    }

    pub(crate) fn apply_resize(&self, height: f64) -> Option<(u64, f64, f64, i32, i32)> {
        if !height.is_finite() {
            return None;
        }
        let next_h = height.clamp(40.0, 420.0);
        let mut guard = self.inner.lock().ok()?;
        if guard.owner_label.is_none() {
            return None;
        }
        let layout = guard.layout.as_mut()?;
        if (layout.card_h - next_h).abs() < 1.0 {
            return None;
        }
        layout.card_h = next_h;
        let (pos_x, pos_y) = layout.compute_position();
        let win_w = layout.card_w + 2.0 * layout.pad;
        let win_h = layout.card_h + 2.0 * layout.pad;
        Some((layout.active_show_gen, win_w, win_h, pos_x, pos_y))
    }

    fn current_geometry_for_show(&self, expected_gen: u64) -> Option<(f64, f64, i32, i32)> {
        if !self.is_show_gen_current(expected_gen) {
            return None;
        }
        let guard = self.inner.lock().ok()?;
        let layout = guard.layout.as_ref()?;
        if layout.active_show_gen != expected_gen {
            return None;
        }
        let (pos_x, pos_y) = layout.compute_position();
        let win_w = layout.card_w + 2.0 * layout.pad;
        let win_h = layout.card_h + 2.0 * layout.pad;
        Some((win_w, win_h, pos_x, pos_y))
    }

    fn next_show_gen(&self) -> u64 {
        self.show_gen
            .fetch_add(1, Ordering::AcqRel)
            .wrapping_add(1)
    }

    fn is_show_gen_current(&self, expected: u64) -> bool {
        self.show_gen.load(Ordering::Acquire) == expected
    }

    fn next_blur_gen(&self) -> u64 {
        self.blur_gen
            .fetch_add(1, Ordering::AcqRel)
            .wrapping_add(1)
    }

    fn is_blur_gen_current(&self, expected: u64) -> bool {
        self.blur_gen.load(Ordering::Acquire) == expected
    }

    fn blur_grace_status(&self) -> Option<Option<Duration>> {
        self.inner.lock().ok().and_then(|g| {
            if !g.focus_mode {
                return None;
            }
            let remaining = g.last_shown_at.and_then(|t| {
                Duration::from_millis(POPUP_SHOW_GRACE_MS).checked_sub(t.elapsed())
            });
            Some(remaining)
        })
    }
}

fn is_app_exiting(app: &AppHandle) -> bool {
    app.try_state::<crate::sync::SyncManager>()
        .is_some_and(|sync| sync.is_exiting())
}

/// Computes the physical `(x, y)` outer position for the `note-popup` window so its visible card
/// aligns horizontally with the anchor and sits 6px below (or flips 6px above) the collapsed owner
/// window, clamped strictly inside `work_area`. `shadow_pad_logical` is subtracted ONLY from the
/// popup origin (never from the owner window rect).
#[allow(clippy::too_many_arguments)]
pub fn compute_note_popup_position(
    owner_inner_x: i32,
    owner_inner_y: i32,
    owner_inner_h: i32,
    anchor_x_logical: f64,
    anchor_w_logical: f64,
    card_w_logical: f64,
    card_h_logical: f64,
    shadow_pad_logical: f64,
    align: &str,
    work_rect: RectPx,
    scale: f64,
) -> (i32, i32) {
    let safe_scale = if scale.is_finite() && scale > 0.1 {
        scale
    } else {
        1.0
    };
    let anchor_x_phys = owner_inner_x + (anchor_x_logical * safe_scale).round() as i32;
    let anchor_w_phys = (anchor_w_logical * safe_scale).round().max(1.0) as i32;
    let card_w_phys = (card_w_logical * safe_scale).round().max(1.0) as i32;
    let card_h_phys = (card_h_logical * safe_scale).round().max(1.0) as i32;
    let pad_phys = (shadow_pad_logical * safe_scale).round().max(0.0) as i32;
    let gap_phys = (POPUP_GAP_LOGICAL * safe_scale).round().max(1.0) as i32;
    let margin_phys = (WORK_AREA_MARGIN_LOGICAL * safe_scale).round().max(1.0) as i32;

    let work_right = work_rect.x + work_rect.width;
    let work_bottom = work_rect.y + work_rect.height;

    let min_x = work_rect.x + margin_phys;
    let max_x = (work_right - card_w_phys - margin_phys).max(min_x);
    let raw_x = match align {
        "start" => anchor_x_phys,
        "end" => anchor_x_phys + anchor_w_phys - card_w_phys,
        _ => anchor_x_phys + (anchor_w_phys - card_w_phys) / 2,
    };
    let card_x = raw_x.clamp(min_x, max_x);

    let owner_bottom = owner_inner_y + owner_inner_h;
    let below_y = owner_bottom + gap_phys;
    let above_y = owner_inner_y - card_h_phys - gap_phys;
    let min_y = work_rect.y + margin_phys;
    let max_y = (work_bottom - card_h_phys - margin_phys).max(min_y);

    let raw_y = if below_y + card_h_phys <= work_bottom - margin_phys {
        below_y
    } else if above_y >= min_y {
        above_y
    } else {
        below_y
    };
    let card_y = raw_y.clamp(min_y, max_y);

    (card_x - pad_phys, card_y - pad_phys)
}

pub fn ensure_note_popup_window(app: &AppHandle) -> Result<(), String> {
    if is_app_exiting(app) || app.get_webview_window(NOTE_POPUP_LABEL).is_some() {
        return Ok(());
    }
    let _guard = popup_build_lock()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if is_app_exiting(app) || app.get_webview_window(NOTE_POPUP_LABEL).is_some() {
        return Ok(());
    }

    let win10_frame = platform::uses_css_rounded_frame();
    let pad = platform::popup_shadow_pad_logical();
    let url = if win10_frame {
        "index.html?view=note-popup&frame=win10"
    } else {
        "index.html?view=note-popup"
    };

    let mut builder =
        webview_window_builder(app, NOTE_POPUP_LABEL, WebviewUrl::App(url.into()))
            .title("DayNote Popup")
            .inner_size(240.0 + 2.0 * pad, 220.0 + 2.0 * pad)
            .decorations(false)
            .resizable(false)
            .maximizable(false)
            .minimizable(false)
            .always_on_top(true)
            .skip_taskbar(true)
            .visible(false)
            .focused(false);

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

    let window = builder.build().map_err(|e| e.to_string())?;
    platform::apply_tool_window_style(&window);
    if !win10_frame {
        platform::apply_rounded_window_corners(&window);
    }

    let blur_app = app.clone();
    window.on_window_event(move |event| {
        if let WindowEvent::Focused(false) = event {
            handle_popup_blur(&blur_app);
        }
    });

    Ok(())
}

pub fn prewarm_note_popup_blocking(app: &AppHandle) {
    let _ = ensure_note_popup_window(app);
}

fn handle_popup_blur(app: &AppHandle) {
    let Some(mgr) = app.try_state::<NotePopupManager>() else {
        return;
    };
    let blur_gen = mgr.next_blur_gen();
    let app_handle = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(POPUP_BLUR_DEBOUNCE_MS));
        let Some(mgr) = app_handle.try_state::<NotePopupManager>() else {
            return;
        };
        if !mgr.is_blur_gen_current(blur_gen) {
            return;
        }
        match mgr.blur_grace_status() {
            None => return,
            Some(Some(remaining)) => {
                std::thread::sleep(remaining + Duration::from_millis(20));
                if !mgr.is_blur_gen_current(blur_gen) || mgr.blur_grace_status().is_none() {
                    return;
                }
            }
            Some(None) => {}
        }
        let focused = app_handle
            .get_webview_window(NOTE_POPUP_LABEL)
            .and_then(|w| w.is_focused().ok())
            .unwrap_or(false);
        if !focused {
            hide_note_popup(&app_handle);
        }
    });
}

pub fn show_note_popup_blocking(
    app: &AppHandle,
    owner_label: String,
    request: ShowNotePopupRequest,
) -> Result<(), String> {
    if is_app_exiting(app) {
        return Ok(());
    }
    let Some(owner_win) = app.get_webview_window(&owner_label) else {
        return Ok(());
    };
    let inner_pos = owner_win.inner_position().map_err(|e| e.to_string())?;
    let inner_size = owner_win.inner_size().map_err(|e| e.to_string())?;
    let fallback_scale = owner_win.scale_factor().unwrap_or(1.0);
    let (work_rect, scale) = if let Some((_win_rect, work, work_scale)) =
        read_window_and_work_area(&owner_win)
    {
        (work, work_scale)
    } else {
        (
            RectPx {
                x: 0,
                y: 0,
                width: 1920,
                height: 1080,
            },
            fallback_scale,
        )
    };

    ensure_note_popup_window(app)?;
    if app.get_webview_window(NOTE_POPUP_LABEL).is_none() {
        return Ok(());
    }

    let card_w = request.width.clamp(120.0, 420.0);
    let card_h = request.height.clamp(40.0, 420.0);
    let pad = platform::popup_shadow_pad_logical();

    let state_payload = NotePopupStatePayload {
        owner_label: owner_label.clone(),
        kind: request.kind.clone(),
        focus: request.focus,
        payload: request.payload,
    };

    let (show_gen, prev_owner) = {
        let mgr = app.state::<NotePopupManager>();
        let show_gen = mgr.next_show_gen();
        let prev_owner = mgr
            .inner
            .lock()
            .ok()
            .and_then(|mut g| {
                let prev = g.owner_label.clone();
                let prev_kind = g.kind.clone();
                g.owner_label = Some(owner_label.clone());
                g.kind = Some(request.kind.clone());
                g.focus_mode = request.focus;
                g.last_shown_at = Some(Instant::now());
                g.latest_payload = Some(state_payload.clone());
                g.layout = Some(PopupLayoutContext {
                    owner_inner_x: inner_pos.x,
                    owner_inner_y: inner_pos.y,
                    owner_inner_h: inner_size.height as i32,
                    anchor_x: request.anchor_x,
                    anchor_width: request.anchor_width,
                    align: request.align.clone(),
                    work_rect,
                    scale,
                    pad,
                    card_w,
                    card_h,
                    active_show_gen: show_gen,
                });
                prev.map(|owner| (owner, prev_kind))
            });
        (show_gen, prev_owner)
    };

    if let Some((prev, prev_kind)) = prev_owner {
        if prev != owner_label {
            if let Some(dock) = app.try_state::<DockManager>() {
                dock.notify_activity(&prev, false, Some(false), None);
            }
            let _ = app.emit_to(
                &prev,
                NOTE_POPUP_CLOSED_EVENT,
                &NotePopupClosedPayload {
                    owner_label: prev.clone(),
                    kind: prev_kind,
                },
            );
        }
    }
    if let Some(dock) = app.try_state::<DockManager>() {
        dock.notify_activity(&owner_label, false, Some(true), None);
    }

    let _ = app.emit_to(NOTE_POPUP_LABEL, NOTE_POPUP_STATE_EVENT, &state_payload);

    let main_app = app.clone();
    let should_focus = request.focus;
    let _ = app.run_on_main_thread(move || {
        let Some((win_w, win_h, pos_x, pos_y)) = main_app
            .try_state::<NotePopupManager>()
            .and_then(|m| m.current_geometry_for_show(show_gen))
        else {
            return;
        };
        let Some(popup) = main_app.get_webview_window(NOTE_POPUP_LABEL) else {
            return;
        };
        let _ = popup.set_size(LogicalSize::new(win_w, win_h));
        let _ = popup.set_position(PhysicalPosition::new(pos_x, pos_y));
        platform::set_window_no_activate(&popup, !should_focus);
        if should_focus {
            let _ = popup.show();
            let _ = popup.unminimize();
            platform::apply_tool_window_style(&popup);
            platform::raise_window_topmost_on_main_thread(&popup);
            let _ = popup.set_focus();
        } else {
            platform::show_topmost_window_no_activate_on_main_thread(&popup);
        }
    });

    Ok(())
}

pub fn resize_note_popup(app: &AppHandle, height: f64) {
    let Some(mgr) = app.try_state::<NotePopupManager>() else {
        return;
    };
    let Some((show_gen, _, _, _, _)) = mgr.apply_resize(height) else {
        return;
    };
    let main_app = app.clone();
    let _ = app.run_on_main_thread(move || {
        let Some((win_w, win_h, pos_x, pos_y)) = main_app
            .try_state::<NotePopupManager>()
            .and_then(|m| m.current_geometry_for_show(show_gen))
        else {
            return;
        };
        let Some(popup) = main_app.get_webview_window(NOTE_POPUP_LABEL) else {
            return;
        };
        let _ = popup.set_size(LogicalSize::new(win_w, win_h));
        let _ = popup.set_position(PhysicalPosition::new(pos_x, pos_y));
    });
}

pub fn hide_note_popup(app: &AppHandle) {
    let released = if let Some(mgr) = app.try_state::<NotePopupManager>() {
        mgr.next_show_gen();
        mgr.next_blur_gen();
        mgr.inner
            .lock()
            .ok()
            .and_then(|mut g| {
                let owner = g.owner_label.take();
                let kind = g.kind.take();
                g.focus_mode = false;
                g.last_shown_at = None;
                g.layout = None;
                owner.map(|o| (o, kind))
            })
    } else {
        None
    };

    if let Some((owner_label, kind)) = released {
        if let Some(dock) = app.try_state::<DockManager>() {
            dock.notify_activity(&owner_label, false, Some(false), None);
        }
        let _ = app.emit_to(
            &owner_label,
            NOTE_POPUP_CLOSED_EVENT,
            &NotePopupClosedPayload { owner_label: owner_label.clone(), kind },
        );
    }

    let app_handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        if let Some(popup) = app_handle.get_webview_window(NOTE_POPUP_LABEL) {
            platform::hide_window(&popup);
        }
    });
}

pub fn hide_note_popup_for_owner(app: &AppHandle, owner_label: &str) {
    let matches_owner = app
        .try_state::<NotePopupManager>()
        .and_then(|mgr| {
            mgr.inner
                .lock()
                .ok()
                .map(|g| g.owner_label.as_deref() == Some(owner_label))
        })
        .unwrap_or(false);
    if matches_owner {
        hide_note_popup(app);
    }
}

pub fn emit_action_to_owner(
    app: &AppHandle,
    owner_label: &str,
    action: serde_json::Value,
) -> Result<(), String> {
    app.emit_to(owner_label, NOTE_POPUP_ACTION_EVENT, action)
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_popup_below_collapsed_owner_and_subtracts_win10_pad_only_from_popup() {
        let work = RectPx {
            x: 0,
            y: 0,
            width: 1920,
            height: 1040,
        };
        let (x, y) = compute_note_popup_position(
            300,
            200,
            44,
            220.0,
            28.0,
            214.0,
            260.0,
            8.0,
            "end",
            work,
            1.0,
        );
        // anchor right = 300 + 220 + 28 = 548; card_x = 548 - 214 = 334; minus pad 8 = 326
        assert_eq!(x, 326);
        // owner bottom = 244; + gap 6 = 250; minus pad 8 = 242
        assert_eq!(y, 242);
    }

    #[test]
    fn flips_popup_above_owner_when_near_bottom_edge_of_work_area() {
        let work = RectPx {
            x: 0,
            y: 0,
            width: 1920,
            height: 1040,
        };
        let (x, y) = compute_note_popup_position(
            100,
            960,
            44,
            12.0,
            20.0,
            240.0,
            120.0,
            0.0,
            "start",
            work,
            1.0,
        );
        assert_eq!(x, 112);
        // owner_y (960) - card_h (120) - gap (6) = 834
        assert_eq!(y, 834);
    }

    #[test]
    fn clamps_popup_horizontally_inside_work_area_on_high_dpi() {
        let work = RectPx {
            x: 1920,
            y: 0,
            width: 1920,
            height: 1080,
        };
        let (x, y) = compute_note_popup_position(
            3600,
            100,
            66,
            180.0,
            24.0,
            220.0,
            140.0,
            8.0,
            "start",
            work,
            1.5,
        );
        // work_right = 3840; card_w = 330; margin = 9; max card_x = 3501; pad = 12 => 3489
        assert_eq!(x, 3489);
        // owner_bottom = 166; + gap 9 = 175; - pad 12 = 163
        assert_eq!(y, 163);
    }

    #[test]
    fn apply_resize_updates_height_and_recomputes_bottom_flip_position() {
        let mgr = NotePopupManager::new();
        let show_gen = mgr.next_show_gen();
        let work = RectPx {
            x: 0,
            y: 0,
            width: 1920,
            height: 1040,
        };
        {
            let mut g = mgr.inner.lock().unwrap();
            g.owner_label = Some("note-1".to_string());
            g.kind = Some("overflow-tabs".to_string());
            g.layout = Some(PopupLayoutContext {
                owner_inner_x: 100,
                owner_inner_y: 860,
                owner_inner_h: 44,
                anchor_x: 12.0,
                anchor_width: 24.0,
                align: "start".to_string(),
                work_rect: work,
                scale: 1.0,
                pad: 8.0,
                card_w: 216.0,
                card_h: 110.0,
                active_show_gen: show_gen,
            });
        }

        // Initially 860 + 44 + 6 + 110 = 1020 <= 1034, so fits below.
        let initial = mgr.current_geometry_for_show(show_gen).unwrap();
        assert_eq!(initial, (232.0, 126.0, 104, 902));

        // Sub-1px change is ignored.
        assert!(mgr.apply_resize(110.4).is_none());

        // Growing to 220px overflows bottom (910 + 220 > 1034) and flips above owner:
        // above_y = 860 - 220 - 6 = 634; minus pad 8 = 626.
        let resized = mgr.apply_resize(220.0).unwrap();
        assert_eq!(resized, (show_gen, 232.0, 236.0, 104, 626));

        // Subsequent show main-thread read sees the resized geometry (no overwrite race).
        let latest = mgr.current_geometry_for_show(show_gen).unwrap();
        assert_eq!(latest, (232.0, 236.0, 104, 626));
    }

    #[test]
    fn apply_resize_returns_none_without_active_owner() {
        let mgr = NotePopupManager::new();
        assert!(mgr.apply_resize(180.0).is_none());
    }

    #[test]
    fn apply_resize_clamps_height_rejects_non_finite_and_invalidates_stale_gen() {
        let mgr = NotePopupManager::new();
        let show_gen = mgr.next_show_gen();
        let work = RectPx {
            x: 0,
            y: 0,
            width: 1920,
            height: 1040,
        };
        {
            let mut g = mgr.inner.lock().unwrap();
            g.owner_label = Some("note-1".to_string());
            g.kind = Some("more-menu".to_string());
            g.layout = Some(PopupLayoutContext {
                owner_inner_x: 100,
                owner_inner_y: 100,
                owner_inner_h: 44,
                anchor_x: 10.0,
                anchor_width: 24.0,
                align: "start".to_string(),
                work_rect: work,
                scale: 1.0,
                pad: 0.0,
                card_w: 214.0,
                card_h: 226.0,
                active_show_gen: show_gen,
            });
        }

        assert!(mgr.apply_resize(f64::NAN).is_none());
        assert!(mgr.apply_resize(f64::INFINITY).is_none());

        let min_clamped = mgr.apply_resize(12.0).unwrap();
        assert_eq!(min_clamped.2, 40.0);

        let max_clamped = mgr.apply_resize(999.0).unwrap();
        assert_eq!(max_clamped.2, 420.0);

        // Advancing show_gen invalidates prior main-thread closures.
        let _next_gen = mgr.next_show_gen();
        assert!(mgr.current_geometry_for_show(show_gen).is_none());
    }
}
