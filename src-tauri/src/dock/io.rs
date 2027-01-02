use daynote_core::{DockEdge, TabGroupPatch};
use tauri::{AppHandle, Manager, WebviewWindow};

use crate::commands::AppState;
use crate::windows::{WindowHost, WindowRegistry};

use super::state::DockManager;
use super::types::RectPx;

pub fn read_window_rect(win: &WebviewWindow) -> Option<RectPx> {
    let pos = win.outer_position().ok()?;
    let size = win.outer_size().ok()?;
    Some(RectPx {
        x: pos.x,
        y: pos.y,
        width: size.width as i32,
        height: size.height as i32,
    })
}

pub fn read_window_and_work_area(win: &WebviewWindow) -> Option<(RectPx, RectPx, f64)> {
    let win_rect = read_window_rect(win)?;
    let scale = win.scale_factor().ok().unwrap_or(1.0).max(0.5);
    let monitor = win
        .current_monitor()
        .ok()
        .flatten()
        .or_else(|| win.primary_monitor().ok().flatten())?;
    let wa = monitor.work_area();
    let work_rect = RectPx {
        x: wa.position.x,
        y: wa.position.y,
        width: wa.size.width as i32,
        height: wa.size.height as i32,
    };
    Some((win_rect, work_rect, scale))
}

pub fn read_monitor_full_rect(win: &WebviewWindow) -> Option<RectPx> {
    let monitor = win
        .current_monitor()
        .ok()
        .flatten()
        .or_else(|| win.primary_monitor().ok().flatten())?;
    let pos = monitor.position();
    let size = monitor.size();
    Some(RectPx {
        x: pos.x,
        y: pos.y,
        width: size.width as i32,
        height: size.height as i32,
    })
}

pub fn read_all_monitor_full_rects(app: &AppHandle) -> Vec<RectPx> {
    app.available_monitors()
        .unwrap_or_default()
        .into_iter()
        .map(|m| {
            let pos = m.position();
            let size = m.size();
            RectPx {
                x: pos.x,
                y: pos.y,
                width: size.width as i32,
                height: size.height as i32,
            }
        })
        .collect()
}

pub fn read_all_monitor_work_areas(app: &AppHandle) -> Vec<RectPx> {
    let primary_rect = app.primary_monitor().ok().flatten().map(|m| {
        let wa = m.work_area();
        RectPx {
            x: wa.position.x,
            y: wa.position.y,
            width: wa.size.width as i32,
            height: wa.size.height as i32,
        }
    });
    let mut rects: Vec<RectPx> = app
        .available_monitors()
        .unwrap_or_default()
        .into_iter()
        .map(|m| {
            let wa = m.work_area();
            RectPx {
                x: wa.position.x,
                y: wa.position.y,
                width: wa.size.width as i32,
                height: wa.size.height as i32,
            }
        })
        .collect();
    if let Some(primary) = primary_rect {
        if let Some(idx) = rects.iter().position(|r| *r == primary) {
            if idx != 0 {
                rects.swap(0, idx);
            }
        } else {
            rects.insert(0, primary);
        }
    }
    rects
}

pub(super) fn persist_normal_geometry(
    app: &AppHandle,
    window_label: &str,
    win_rect: RectPx,
    scale: f64,
    collapsed: bool,
) {
    let lx = (win_rect.x as f64 / scale).round();
    let ly = (win_rect.y as f64 / scale).round();
    let lw = (win_rect.width as f64 / scale).round().max(240.0);
    let lh = if collapsed {
        None
    } else {
        Some((win_rect.height as f64 / scale).round().max(180.0))
    };

    let Some(host) = app
        .try_state::<WindowRegistry>()
        .and_then(|reg| reg.host_for_label(window_label))
    else {
        return;
    };

    let state = app.state::<AppState>();
    if let Ok(store) = state.store.lock() {
        match host {
            WindowHost::Single(note_id) => {
                let _ = store.set_geometry(&note_id, lx, ly, lw, lh);
            }
            WindowHost::Group(group_id) => {
                if let Some(height) = lh {
                    let _ = store.set_tab_group_geometry(&group_id, lx, ly, lw, height);
                } else {
                    let _ = store.patch_tab_group(
                        &group_id,
                        TabGroupPatch {
                            x: Some(lx),
                            y: Some(ly),
                            width: Some(lw),
                            ..Default::default()
                        },
                    );
                }
            }
        }
    };
}

pub(super) fn persist_geometry_and_dock(
    app: &AppHandle,
    window_label: &str,
    phys_x: i32,
    phys_y: i32,
    win_rect: RectPx,
    scale: f64,
    dock_edge: Option<DockEdge>,
) {
    let collapsed = app
        .state::<DockManager>()
        .inner
        .lock()
        .ok()
        .and_then(|g| g.windows.get(window_label).map(|rt| rt.collapsed))
        .unwrap_or(false);

    let lx = (phys_x as f64 / scale).round();
    let ly = (phys_y as f64 / scale).round();
    let lw = (win_rect.width as f64 / scale).round().max(240.0);
    let lh = if collapsed {
        None
    } else {
        Some((win_rect.height as f64 / scale).round().max(180.0))
    };

    let Some(host) = app
        .try_state::<WindowRegistry>()
        .and_then(|reg| reg.host_for_label(window_label))
    else {
        return;
    };

    let state = app.state::<AppState>();
    if let Ok(store) = state.store.lock() {
        match host {
            WindowHost::Single(note_id) => {
                let _ = store.set_geometry(&note_id, lx, ly, lw, lh);
                let _ = store.set_dock_edge(&note_id, dock_edge);
            }
            WindowHost::Group(group_id) => {
                if let Some(height) = lh {
                    let _ = store.set_tab_group_geometry(&group_id, lx, ly, lw, height);
                } else {
                    let _ = store.patch_tab_group(
                        &group_id,
                        TabGroupPatch {
                            x: Some(lx),
                            y: Some(ly),
                            width: Some(lw),
                            ..Default::default()
                        },
                    );
                }
                let _ = store.set_tab_group_dock_edge(&group_id, dock_edge);
            }
        }
    };
}

