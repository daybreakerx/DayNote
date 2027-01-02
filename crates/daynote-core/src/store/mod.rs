mod groups;
mod io;
mod migration;
mod notes;
mod scan;

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};

use crate::error::CoreError;
use crate::meta_store::{MetaDocument, MetaStore, NoteRecord};

use self::io::normalize_record;

pub use self::groups::{
    normalize_groups, promote_tab_into_top_two, promote_tab_into_visible_slots,
};
pub use self::io::validate_title;

/// A Markdown file in the notes directory that could not be decoded as valid UTF-8.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UnreadableFile {
    pub file_name: String,
    pub reason: String,
}

/// Result of reconciling `.daynote/meta.json` with the Markdown files on disk.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SyncReport {
    /// `(note_id, new_title)` for files renamed outside DayNote.
    pub renamed: Vec<(String, String)>,
    /// Newly tracked note ids.
    pub added: Vec<String>,
    /// Removed note ids whose Markdown files disappeared.
    pub removed: Vec<String>,
    /// Note ids whose Markdown content changed on disk.
    pub content_changed: Vec<String>,
    /// Markdown files skipped during scan due to invalid UTF-8 encoding.
    pub unreadable_files: Vec<UnreadableFile>,
    /// Tracked note ids whose backing Markdown file is currently unreadable (non-UTF-8).
    pub unreadable_note_ids: HashSet<String>,
}

impl SyncReport {
    pub fn is_empty(&self) -> bool {
        self.renamed.is_empty()
            && self.added.is_empty()
            && self.removed.is_empty()
            && self.content_changed.is_empty()
    }
}

#[derive(Debug, Clone, Default)]
struct ScanDiagnostics {
    unreadable_files: Vec<UnreadableFile>,
    unreadable_note_ids: HashSet<String>,
}

#[derive(Debug, Clone)]
struct DiskFile {
    file_name: String,
    title: String,
    path: PathBuf,
    file_id: Option<String>,
    raw_content: String,
    content_hash: String,
}

#[derive(Debug, Clone)]
pub struct NoteStore {
    notes_dir: PathBuf,
    diagnostics: Arc<Mutex<ScanDiagnostics>>,
}

impl NoteStore {
    pub fn new(notes_dir: PathBuf) -> Result<Self, CoreError> {
        fs::create_dir_all(&notes_dir)?;
        let store = Self {
            notes_dir,
            diagnostics: Arc::new(Mutex::new(ScanDiagnostics::default())),
        };
        store.sync_directory()?;
        Ok(store)
    }

    pub fn notes_dir(&self) -> &Path {
        &self.notes_dir
    }

    pub fn unreadable_files(&self) -> Vec<UnreadableFile> {
        self.diagnostics
            .lock()
            .map(|d| d.unreadable_files.clone())
            .unwrap_or_default()
    }

    pub fn unreadable_note_ids(&self) -> HashSet<String> {
        self.diagnostics
            .lock()
            .map(|d| d.unreadable_note_ids.clone())
            .unwrap_or_default()
    }

    fn meta_store(&self) -> MetaStore {
        MetaStore::new(&self.notes_dir)
    }

    fn load_document(&self) -> Result<MetaDocument, CoreError> {
        let mut doc = self.meta_store().load_document()?;
        for record in &mut doc.notes {
            normalize_record(record);
        }
        Ok(doc)
    }

    fn save_document(&self, doc: &MetaDocument) -> Result<(), CoreError> {
        self.meta_store().save_document(doc)
    }

    pub fn list_records(&self) -> Result<Vec<NoteRecord>, CoreError> {
        Ok(self.load_document()?.notes)
    }
}
