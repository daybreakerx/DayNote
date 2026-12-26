use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use notify::{recommended_watcher, Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use crate::commands::AppState;
use crate::windows::{
    close_window_by_label, emit_window_tabs_changed, WindowHost, WindowRegistry,
};

pub const NOTE_UPDATED_EVENT: &str = "daynote://note-updated";

const DEBOUNCE_MS: u64 = 300;
const INTERNAL_WRITE_SUPPRESS_MS: u64 = 600;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct NoteUpdatedPayload {
    note_id: String,
    title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    content: Option<String>,
}

pub struct NotesWatcher {
    watcher: Mutex<Option<RecommendedWatcher>>,
    tx: mpsc::Sender<()>,
    suppress_until: Arc<Mutex<Option<Instant>>>,
}

impl NotesWatcher {
    pub fn new(app: &AppHandle, notes_dir: PathBuf) -> Result<Self, String> {
        let (tx, rx) = mpsc::channel::<()>();
        let suppress_until = Arc::new(Mutex::new(None));
        let worker_app = app.clone();
        let worker_suppress = Arc::clone(&suppress_until);
        thread::spawn(move || debounce_worker(worker_app, rx, worker_suppress));

        let watcher = build_watcher(&notes_dir, tx.clone())?;
        Ok(Self {
            watcher: Mutex::new(Some(watcher)),
            tx,
            suppress_until,
        })
    }

    /// Hot-swaps the watched directory after the user changes the notes storage directory.
    pub fn rewatch(&self, new_dir: PathBuf) {
        match build_watcher(&new_dir, self.tx.clone()) {
            Ok(watcher) => {
                if let Ok(mut guard) = self.watcher.lock() {
                    *guard = Some(watcher);
                }
            }
            Err(error) => {
                eprintln!(
                    "DayNote watcher failed to watch {}: {error}",
                    new_dir.display()
                );
            }
        }
    }

    /// Marks an imminent or completed app-internal file write so the watcher defers its
    /// reconciliation until the burst settles instead of racing our own writes.
    pub fn mark_internal_write(&self) {
        if let Ok(mut guard) = self.suppress_until.lock() {
            let deadline = Instant::now() + Duration::from_millis(INTERNAL_WRITE_SUPPRESS_MS);
            if guard.map_or(true, |existing| deadline > existing) {
                *guard = Some(deadline);
            }
        }
    }
}

pub fn mark_internal_write(app: &AppHandle) {
    if let Some(watcher) = app.try_state::<NotesWatcher>() {
        watcher.mark_internal_write();
    }
}

fn is_relevant_path(path: &Path) -> bool {
    let Some(file_name) = path.file_name().and_then(|name| name.to_str()) else {
        return false;
    };
    if file_name.starts_with('.') {
        return false;
    }
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("md"))
}

fn is_relevant_event(event: &Event) -> bool {
    if matches!(event.kind, EventKind::Access(_)) {
        return false;
    }
    event.paths.iter().any(|path| is_relevant_path(path))
}

fn build_watcher(notes_dir: &Path, tx: mpsc::Sender<()>) -> Result<RecommendedWatcher, String> {
    let mut watcher = recommended_watcher(move |result: Result<Event, notify::Error>| {
        if let Ok(event) = result {
            if is_relevant_event(&event) {
                let _ = tx.send(());
            }
        }
    })
    .map_err(|error| error.to_string())?;
    watcher
        .watch(notes_dir, RecursiveMode::NonRecursive)
        .map_err(|error| error.to_string())?;
    Ok(watcher)
}

fn debounce_worker(
    app: AppHandle,
    rx: mpsc::Receiver<()>,
    suppress_until: Arc<Mutex<Option<Instant>>>,
) {
    loop {
        if rx.recv().is_err() {
            break;
        }
        let mut deadline = Instant::now() + Duration::from_millis(DEBOUNCE_MS);
        loop {
            let now = Instant::now();
            if let Ok(guard) = suppress_until.lock() {
                if let Some(until) = *guard {
                    if until > deadline {
                        deadline = until;
                    }
                }
            }
            if now >= deadline {
                break;
            }
            match rx.recv_timeout(deadline - now) {
                Ok(()) => {
                    deadline = Instant::now() + Duration::from_millis(DEBOUNCE_MS);
                }
                Err(RecvTimeoutError::Timeout) => {
                    let now = Instant::now();
                    let suppression = suppress_until.lock().ok().and_then(|guard| *guard);
                    if let Some(until) = suppression {
                        if until > now {
                            deadline = until;
                            continue;
                        }
                    }
                    break;
                }
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
        reconcile(&app);
    }
}

fn reconcile(app: &AppHandle) {
    let state = app.state::<AppState>();
    let registry = app.state::<WindowRegistry>();

    let (renamed_targets, content_targets, labels_to_close, mut tabs_to_refresh) = {
        let Ok(store) = state.store.lock() else {
            return;
        };
        let report = match store.sync_directory() {
            Ok(report) => report,
            Err(err) => {
                eprintln!("[DayNote] warn: watcher reconcile sync_directory failed: {err}");
                return;
            }
        };
        if report.is_empty() {
            return;
        }

        let mut renamed_targets = Vec::new();
        for (note_id, new_title) in &report.renamed {
            if let Some(label) = registry.find_label_for_note(note_id, &store) {
                renamed_targets.push((label, note_id.clone(), new_title.clone()));
            }
        }

        let mut content_targets = Vec::new();
        for note_id in &report.content_changed {
            if let Ok(note) = store.get_note(note_id) {
                if let Some(label) = registry.find_label_for_note(note_id, &store) {
                    content_targets.push((label, note));
                }
            }
        }

        let existing_note_ids: HashSet<String> = store
            .list_notes()
            .unwrap_or_default()
            .into_iter()
            .map(|n| n.meta.id)
            .collect();
        let existing_groups = store.list_tab_groups().unwrap_or_default();

        let mut labels_to_close: Vec<String> = Vec::new();
        let mut tabs_to_refresh: HashSet<String> = HashSet::new();

        for (label, host) in registry.all_entries() {
            match host {
                WindowHost::Single(note_id) => {
                    if !existing_note_ids.contains(&note_id) {
                        labels_to_close.push(label);
                    }
                }
                WindowHost::Group(group_id) => {
                    if let Some(group) = existing_groups.iter().find(|g| g.id == group_id) {
                        let prev_members = registry.known_group_members(&group_id);
                        if prev_members.as_ref() != Some(&group.note_ids)
                            || !report.removed.is_empty()
                        {
                            registry.set_group_members(&group_id, group.note_ids.clone());
                            tabs_to_refresh.insert(label);
                        }
                    } else {
                        // Group was dissolved to 1 remaining note or lost all notes.
                        let remaining: Vec<String> = registry
                            .known_group_members(&group_id)
                            .unwrap_or_default()
                            .into_iter()
                            .filter(|id| existing_note_ids.contains(id))
                            .collect();
                        registry.remove_group_members(&group_id);
                        if remaining.len() == 1 {
                            registry.set_host(&label, WindowHost::Single(remaining[0].clone()));
                            tabs_to_refresh.insert(label);
                        } else {
                            labels_to_close.push(label);
                        }
                    }
                }
            }
        }

        (
            renamed_targets,
            content_targets,
            labels_to_close,
            tabs_to_refresh,
        )
    };

    for (label, note_id, new_title) in renamed_targets {
        if app.get_webview_window(&label).is_some() {
            let _ = app.emit_to(
                &label,
                NOTE_UPDATED_EVENT,
                NoteUpdatedPayload {
                    note_id,
                    title: new_title,
                    content: None,
                },
            );
            tabs_to_refresh.insert(label);
        }
    }

    for (label, note) in content_targets {
        if app.get_webview_window(&label).is_some() {
            let _ = app.emit_to(
                &label,
                NOTE_UPDATED_EVENT,
                NoteUpdatedPayload {
                    note_id: note.meta.id.clone(),
                    title: note.meta.title.clone(),
                    content: Some(note.content),
                },
            );
            tabs_to_refresh.insert(label);
        }
    }

    let closed_set: HashSet<String> = labels_to_close.iter().cloned().collect();
    for label in labels_to_close {
        close_window_by_label(app, &label);
    }

    for label in tabs_to_refresh {
        if !closed_set.contains(&label) && app.get_webview_window(&label).is_some() {
            let _ = emit_window_tabs_changed(app, &label);
        }
    }

    crate::tray::emit_tray_refresh(app);
    if let Some(sync) = app.try_state::<crate::sync::SyncManager>() {
        sync.notify_local_content_change();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_top_level_markdown_paths_are_relevant() {
        assert!(is_relevant_path(Path::new("C:/notes/hello.md")));
        assert!(is_relevant_path(Path::new("C:/notes/HELLO.MD")));
        assert!(!is_relevant_path(Path::new("C:/notes/.daynote/meta.json")));
        assert!(!is_relevant_path(Path::new("C:/notes/.hidden.md")));
        assert!(!is_relevant_path(Path::new("C:/notes/notes.txt")));
        assert!(!is_relevant_path(Path::new("C:/notes")));
    }

    #[test]
    fn note_updated_payload_serializes_camel_case_and_omits_absent_content() {
        let title_only = NoteUpdatedPayload {
            note_id: "abc".to_string(),
            title: "New Title".to_string(),
            content: None,
        };
        assert_eq!(
            serde_json::to_value(&title_only).unwrap(),
            serde_json::json!({ "noteId": "abc", "title": "New Title" })
        );

        let with_content = NoteUpdatedPayload {
            note_id: "abc".to_string(),
            title: "New Title".to_string(),
            content: Some("# Body".to_string()),
        };
        assert_eq!(
            serde_json::to_value(&with_content).unwrap(),
            serde_json::json!({
                "noteId": "abc",
                "title": "New Title",
                "content": "# Body"
            })
        );
    }
}
