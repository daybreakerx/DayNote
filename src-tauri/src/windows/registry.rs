use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

use daynote_core::{DockEdge, Note, NoteColor, NoteStore};
use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WindowHost {
    Single(String),
    Group(String),
}

#[derive(Default)]
struct WindowRegistryInner {
    hosts: HashMap<String, WindowHost>,
    group_members: HashMap<String, Vec<String>>,
    pending_focus_on_reveal: HashSet<String>,
}

#[derive(Clone, Default)]
pub struct WindowRegistry {
    inner: Arc<Mutex<WindowRegistryInner>>,
}

impl WindowRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&self, label: String, host: WindowHost) {
        if let Ok(mut guard) = self.inner.lock() {
            guard.hosts.insert(label, host);
        }
    }

    pub fn set_host(&self, label: &str, host: WindowHost) {
        if let Ok(mut guard) = self.inner.lock() {
            guard.hosts.insert(label.to_string(), host);
        }
    }

    pub fn remove(&self, label: &str) -> Option<WindowHost> {
        let mut guard = self.inner.lock().ok()?;
        guard.pending_focus_on_reveal.remove(label);
        let removed = guard.hosts.remove(label);
        if let Some(WindowHost::Group(ref group_id)) = removed {
            guard.group_members.remove(group_id);
        }
        removed
    }

    pub fn mark_focus_on_reveal(&self, label: &str) {
        if let Ok(mut guard) = self.inner.lock() {
            guard.pending_focus_on_reveal.insert(label.to_string());
        }
    }

    pub fn take_focus_on_reveal(&self, label: &str) -> bool {
        self.inner
            .lock()
            .ok()
            .map(|mut guard| guard.pending_focus_on_reveal.remove(label))
            .unwrap_or(false)
    }

    pub fn host_for_label(&self, label: &str) -> Option<WindowHost> {
        self.inner
            .lock()
            .ok()
            .and_then(|guard| guard.hosts.get(label).cloned())
    }

    pub fn label_for_group(&self, group_id: &str) -> Option<String> {
        self.inner.lock().ok().and_then(|guard| {
            guard.hosts.iter().find_map(|(label, host)| match host {
                WindowHost::Group(id) if id == group_id => Some(label.clone()),
                _ => None,
            })
        })
    }

    pub fn label_for_single_note(&self, note_id: &str) -> Option<String> {
        self.inner.lock().ok().and_then(|guard| {
            guard.hosts.iter().find_map(|(label, host)| match host {
                WindowHost::Single(id) if id == note_id => Some(label.clone()),
                _ => None,
            })
        })
    }

    pub fn find_label_for_note(&self, note_id: &str, store: &NoteStore) -> Option<String> {
        if let Some(label) = self.label_for_single_note(note_id) {
            return Some(label);
        }
        if let Ok(Some(group)) = store.find_group_for_note(note_id) {
            if let Some(label) = self.label_for_group(&group.id) {
                return Some(label);
            }
        }
        None
    }

    pub fn set_group_members(&self, group_id: &str, note_ids: Vec<String>) {
        if let Ok(mut guard) = self.inner.lock() {
            guard.group_members.insert(group_id.to_string(), note_ids);
        }
    }

    pub fn known_group_members(&self, group_id: &str) -> Option<Vec<String>> {
        self.inner
            .lock()
            .ok()
            .and_then(|guard| guard.group_members.get(group_id).cloned())
    }

    pub fn remove_group_members(&self, group_id: &str) {
        if let Ok(mut guard) = self.inner.lock() {
            guard.group_members.remove(group_id);
        }
    }

    pub fn all_entries(&self) -> Vec<(String, WindowHost)> {
        self.inner
            .lock()
            .map(|guard| {
                guard
                    .hosts
                    .iter()
                    .map(|(k, v)| (k.clone(), v.clone()))
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn clear(&self) {
        if let Ok(mut guard) = self.inner.lock() {
            guard.hosts.clear();
            guard.group_members.clear();
            guard.pending_focus_on_reveal.clear();
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TabSummary {
    pub id: String,
    pub title: String,
    pub color: NoteColor,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowTabsPayload {
    pub window_label: String,
    pub group_id: Option<String>,
    pub active_note: Note,
    pub tabs: Vec<TabSummary>,
    pub pinned: bool,
    pub collapsed: bool,
    pub dock_edge: Option<DockEdge>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MergePreviewPayload {
    pub active: bool,
    pub incoming_count: usize,
}
