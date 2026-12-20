use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use notify::{recommended_watcher, Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use crate::commands::AppState;
use crate::dock::DockManager;
use crate::windows::{close_note_window, window_label_for_note};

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
    let (report, refreshed_notes) = {
        let Ok(store) = state.store.lock() else {
            return;
        };
        let Ok(report) = store.sync_directory() else {
            return;
        };
        if report.is_empty() {
            return;
        }
        let mut refreshed = Vec::new();
        for note_id in &report.content_changed {
            if let Ok(note) = store.get_note(note_id) {
                refreshed.push(note);
            }
        }
        (report, refreshed)
    };

    for (note_id, new_title) in &report.renamed {
        let label = window_label_for_note(note_id);
        if app.get_webview_window(&label).is_some() {
            let _ = app.emit_to(
                &label,
                NOTE_UPDATED_EVENT,
                NoteUpdatedPayload {
                    note_id: note_id.clone(),
                    title: new_title.clone(),
                    content: None,
                },
            );
        }
    }

    for note in refreshed_notes {
        let label = window_label_for_note(&note.meta.id);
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
        }
    }

    let dock = app.state::<DockManager>();
    for note_id in &report.removed {
        dock.unregister_window_and_rebalance(app, note_id);
        close_note_window(app, note_id);
    }

    crate::tray::emit_tray_refresh(app);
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
