use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use chrono::Utc;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::error::CoreError;
use crate::file_id::read_file_id;
use crate::markdown::{content_hash, extract_legacy_daynote_frontmatter, sha256_hex};
use crate::meta_store::{atomic_write, MetaDocument, MetaStore, NoteRecord};
use crate::model::{
    CreateNoteInput, DetachTabOutcome, DirectorySwitchMode, DockEdge, Note, NoteColor, NoteMeta,
    NotePatch, TabGroupMeta, TabGroupPatch,
};

const WELCOME_NOTE_TITLE: &str = "欢迎使用 DayNote";
const WELCOME_NOTE_CONTENT: &str = "# 欢迎使用 DayNote\n\n\
点击任意文字即可像 **Obsidian** 一样展开原始 Markdown 语法，移开光标自动恢复渲染。\n\n\
- [ ] 点击顶部标题可直接重命名便签文件\n\
- [x] 纯净本地 `.md` 存储，不污染你的 Obsidian Frontmatter\n\
- [ ] 拖到屏幕左/右/上边缘可贴边隐藏，点锁图标可暂时保持展开\n\
- [ ] 右键系统托盘图标可打开设置、切换存储目录与自定义快捷键\n\n\
> 快捷键 `Ctrl+Alt+N` 可随时新建一张便签。\n";

const WELCOME_NOTE_TITLE_EN: &str = "Welcome to DayNote";
const WELCOME_NOTE_CONTENT_EN: &str = "# Welcome to DayNote\n\n\
Click any line to reveal raw **Obsidian-style** Markdown syntax; move the cursor away to render it cleanly.\n\n\
- [ ] Click the top title to rename the note file directly\n\
- [x] Pure local `.md` storage — never pollutes your Obsidian frontmatter\n\
- [ ] Drag to the left, right, or top screen edge to auto-hide; click the lock icon to keep it expanded\n\
- [ ] Right-click the system tray icon to open Settings, change the storage folder, or customize shortcuts\n\n\
> Press `Ctrl+Alt+N` anytime to create a new note.\n";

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

    fn scan_disk(&self) -> Result<(Vec<DiskFile>, Vec<UnreadableFile>), CoreError> {
        fs::create_dir_all(&self.notes_dir)?;
        let mut files = Vec::new();
        let mut unreadable = Vec::new();
        for entry in fs::read_dir(&self.notes_dir)? {
            let entry = match entry {
                Ok(entry) => entry,
                Err(err) if err.kind() == ErrorKind::NotFound => continue,
                Err(err) => return Err(CoreError::Io(err)),
            };
            let file_name_os = entry.file_name();
            let Some(file_name) = file_name_os.to_str() else {
                continue;
            };
            if file_name.starts_with('.') {
                continue;
            }
            let Some(title) = file_name.strip_suffix(".md") else {
                continue;
            };
            if title.is_empty() {
                continue;
            }
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let raw_content = match read_string_for_scan(&path)? {
                ScanReadResult::Content(content) => content,
                ScanReadResult::NotFound => continue,
                ScanReadResult::InvalidUtf8(reason) => {
                    unreadable.push(UnreadableFile {
                        file_name: file_name.to_string(),
                        reason,
                    });
                    continue;
                }
            };
            let file_id = read_file_id(&path);
            let content_hash = content_hash(&raw_content);
            files.push(DiskFile {
                file_name: file_name.to_string(),
                title: title.to_string(),
                path,
                file_id,
                raw_content,
                content_hash,
            });
        }
        files.sort_by(|a, b| a.file_name.cmp(&b.file_name));
        unreadable.sort_by(|a, b| a.file_name.cmp(&b.file_name));
        Ok((files, unreadable))
    }

    /// Scans top-level `*.md` files and reconciles them with `.daynote/meta.json`.
    ///
    /// Matching order:
    /// 1. exact `file_name` match (updates `file_id`/`content_hash`, keeps UI state);
    /// 2. remaining orphans vs untracked files by OS `file_id`;
    /// 3. remaining orphans vs untracked files by unique non-empty `content_hash`;
    /// 4. untracked files become legacy-migrated notes or brand-new plain notes;
    /// 5. unmatched orphan records are removed (preserving tracked non-UTF-8 files).
    pub fn sync_directory(&self) -> Result<SyncReport, CoreError> {
        fs::create_dir_all(&self.notes_dir)?;
        let meta_store = self.meta_store();
        let meta_existed = meta_store.exists();
        let doc = meta_store.load_document()?;
        let mut records = doc.notes;
        let mut groups = doc.groups;
        let mut dirty = !meta_existed;
        for record in &mut records {
            if normalize_record(record) {
                dirty = true;
            }
        }

        let (disk_files, unreadable_files) = self.scan_disk()?;
        let mut report = SyncReport {
            unreadable_files,
            ..Default::default()
        };
        let mut disk_matched = vec![false; disk_files.len()];
        let mut record_matched = vec![false; records.len()];

        // 0. Preserve tracked records whose backing file is currently unreadable (non-UTF-8).
        for (rec_idx, record) in records.iter().enumerate() {
            let is_unreadable = report.unreadable_files.iter().any(|u| {
                u.file_name == record.file_name || name_conflicts(&u.file_name, &record.file_name)
            });
            if is_unreadable {
                record_matched[rec_idx] = true;
                report.unreadable_note_ids.insert(record.meta.id.clone());
            }
        }

        // 1. Exact file_name matches.
        for (rec_idx, record) in records.iter_mut().enumerate() {
            if record_matched[rec_idx] {
                continue;
            }
            let mut found_disk = None;
            for (disk_idx, disk) in disk_files.iter().enumerate() {
                if !disk_matched[disk_idx] && disk.file_name == record.file_name {
                    found_disk = Some(disk_idx);
                    break;
                }
            }
            let Some(disk_idx) = found_disk else {
                continue;
            };
            disk_matched[disk_idx] = true;
            record_matched[rec_idx] = true;
            let disk = &disk_files[disk_idx];
            if record.content_hash != disk.content_hash {
                record.content_hash = disk.content_hash.clone();
                report.content_changed.push(record.meta.id.clone());
                dirty = true;
            }
            if update_record_file_id(record, &disk.file_id) {
                dirty = true;
            }
            if record.meta.title != disk.title {
                record.meta.title = disk.title.clone();
                dirty = true;
            }
        }

        // 2a. Rename tracking by exact OS file_id.
        for rec_idx in 0..records.len() {
            if record_matched[rec_idx] {
                continue;
            }
            let Some(fid) = records[rec_idx]
                .file_id
                .clone()
                .filter(|id| !id.is_empty())
            else {
                continue;
            };
            let mut found_disk = None;
            for (disk_idx, disk) in disk_files.iter().enumerate() {
                if !disk_matched[disk_idx] && disk.file_id.as_deref() == Some(fid.as_str()) {
                    found_disk = Some(disk_idx);
                    break;
                }
            }
            let Some(disk_idx) = found_disk else {
                continue;
            };
            disk_matched[disk_idx] = true;
            record_matched[rec_idx] = true;
            let disk = &disk_files[disk_idx];
            let old_hash = records[rec_idx].content_hash.clone();
            records[rec_idx].file_name = disk.file_name.clone();
            records[rec_idx].meta.title = disk.title.clone();
            records[rec_idx].file_id = disk.file_id.clone();
            records[rec_idx].content_hash = disk.content_hash.clone();
            if old_hash != disk.content_hash {
                report
                    .content_changed
                    .push(records[rec_idx].meta.id.clone());
            }
            report
                .renamed
                .push((records[rec_idx].meta.id.clone(), disk.title.clone()));
            dirty = true;
        }

        // 2b. Rename tracking by unique non-empty content hash.
        let empty_hash = content_hash("");
        let mut orphan_hash_counts: HashMap<String, usize> = HashMap::new();
        for (rec_idx, record) in records.iter().enumerate() {
            if record_matched[rec_idx] {
                continue;
            }
            if record.content_hash.is_empty() || record.content_hash == empty_hash {
                continue;
            }
            *orphan_hash_counts
                .entry(record.content_hash.clone())
                .or_insert(0) += 1;
        }
        let mut disk_hash_counts: HashMap<String, usize> = HashMap::new();
        for (disk_idx, disk) in disk_files.iter().enumerate() {
            if disk_matched[disk_idx] {
                continue;
            }
            if disk.raw_content.is_empty()
                || disk.content_hash.is_empty()
                || disk.content_hash == empty_hash
            {
                continue;
            }
            *disk_hash_counts
                .entry(disk.content_hash.clone())
                .or_insert(0) += 1;
        }
        for rec_idx in 0..records.len() {
            if record_matched[rec_idx] {
                continue;
            }
            let hash = records[rec_idx].content_hash.clone();
            if hash.is_empty() || hash == empty_hash {
                continue;
            }
            if orphan_hash_counts.get(&hash).copied().unwrap_or(0) != 1 {
                continue;
            }
            if disk_hash_counts.get(&hash).copied().unwrap_or(0) != 1 {
                continue;
            }
            let mut found_disk = None;
            for (disk_idx, disk) in disk_files.iter().enumerate() {
                if !disk_matched[disk_idx] && disk.content_hash == hash {
                    found_disk = Some(disk_idx);
                    break;
                }
            }
            let Some(disk_idx) = found_disk else {
                continue;
            };
            disk_matched[disk_idx] = true;
            record_matched[rec_idx] = true;
            let disk = &disk_files[disk_idx];
            records[rec_idx].file_name = disk.file_name.clone();
            records[rec_idx].meta.title = disk.title.clone();
            records[rec_idx].file_id = disk.file_id.clone();
            records[rec_idx].content_hash = disk.content_hash.clone();
            report
                .renamed
                .push((records[rec_idx].meta.id.clone(), disk.title.clone()));
            dirty = true;
        }

        // 3. Remaining untracked files: migrate legacy DayNote files or register new ones.
        let mut used_ids: HashSet<String> = records.iter().map(|r| r.meta.id.clone()).collect();
        let mut added_records: Vec<NoteRecord> = Vec::new();
        for disk_idx in 0..disk_files.len() {
            if disk_matched[disk_idx] {
                continue;
            }
            let disk = &disk_files[disk_idx];
            let title = disk.title.clone();
            if let Some((legacy, cleaned)) =
                extract_legacy_daynote_frontmatter(&disk.raw_content)
            {
                let id = legacy
                    .id
                    .as_deref()
                    .filter(|id| !id.is_empty() && is_valid_note_id(id) && !used_ids.contains(*id))
                    .map(|id| id.to_string())
                    .unwrap_or_else(|| generate_unique_id(&mut used_ids));
                used_ids.insert(id.clone());
                let mut meta = NoteMeta::new_with_title(id.clone(), title.clone());
                legacy.apply_ui_to_meta(&mut meta);
                meta.title = title;
                meta.id = id.clone();

                atomic_write(&disk.path, cleaned.as_bytes())?;
                let new_file_id = read_file_id(&disk.path);
                let new_hash = content_hash(&cleaned);
                added_records.push(NoteRecord {
                    meta,
                    file_name: disk.file_name.clone(),
                    file_id: new_file_id,
                    content_hash: new_hash,
                });
                report.added.push(id);
            } else {
                let id = generate_unique_id(&mut used_ids);
                let meta = NoteMeta::new_with_title(id.clone(), title);
                added_records.push(NoteRecord {
                    meta,
                    file_name: disk.file_name.clone(),
                    file_id: disk.file_id.clone(),
                    content_hash: disk.content_hash.clone(),
                });
                report.added.push(id);
            }
            dirty = true;
        }

        // 4. Drop unmatched orphan records and append newly tracked records.
        let mut final_records =
            Vec::with_capacity(records.len() + added_records.len());
        for (rec_idx, record) in records.into_iter().enumerate() {
            if record_matched[rec_idx] {
                final_records.push(record);
            } else {
                report.removed.push(record.meta.id.clone());
                dirty = true;
            }
        }
        final_records.extend(added_records);

        if normalize_groups(&mut final_records, &mut groups) {
            dirty = true;
        }

        if dirty {
            meta_store.save_document(&MetaDocument {
                notes: final_records,
                groups,
            })?;
        }
        if let Ok(mut diag) = self.diagnostics.lock() {
            diag.unreadable_files = report.unreadable_files.clone();
            diag.unreadable_note_ids = report.unreadable_note_ids.clone();
        }
        Ok(report)
    }

    /// Handles an explicit OS rename event for a tracked Markdown file, immediately
    /// updating `file_name`, `meta.title` and `file_id` in `.daynote/meta.json`.
    pub fn handle_external_rename(
        &self,
        old_file_name: &str,
        new_file_name: &str,
    ) -> Result<Option<Note>, CoreError> {
        fs::create_dir_all(&self.notes_dir)?;
        let old_raw = normalize_event_file_name(old_file_name);
        let new_raw = normalize_event_file_name(new_file_name);
        if old_raw.is_empty() || new_raw.is_empty() {
            return Ok(None);
        }
        let old_candidates = if old_raw.ends_with(".md") {
            vec![old_raw.clone()]
        } else {
            vec![old_raw.clone(), format_file_name(&old_raw)]
        };
        let new_name = if new_raw.ends_with(".md") {
            new_raw
        } else if self.notes_dir.join(&new_raw).exists() {
            new_raw
        } else {
            format_file_name(&new_raw)
        };

        let meta_store = self.meta_store();
        let mut doc = meta_store.load_document()?;
        for record in &mut doc.notes {
            normalize_record(record);
        }

        let Some(pos) = doc.notes.iter().position(|record| {
            old_candidates
                .iter()
                .any(|candidate| candidate == &record.file_name)
        }) else {
            // The event may race with (or arrive after) a directory sync.
            let _ = self.sync_directory()?;
            let synced = self.load_document()?.notes;
            let new_candidates = if new_name.ends_with(".md") {
                vec![new_name.clone()]
            } else {
                vec![new_name.clone(), format_file_name(&new_name)]
            };
            let Some(record) = synced
                .iter()
                .find(|record| new_candidates.iter().any(|c| c == &record.file_name))
            else {
                return Ok(None);
            };
            let content =
                read_note_file(&self.notes_dir.join(&record.file_name), &record.meta.id)?;
            return Ok(Some(Note {
                meta: record.meta.clone(),
                content,
            }));
        };

        let new_title = title_from_file_name(&new_name);
        if doc
            .notes
            .iter()
            .enumerate()
            .any(|(idx, record)| idx != pos && name_conflicts(&record.file_name, &new_name))
        {
            return Err(CoreError::DuplicateTitle(new_title));
        }

        let target_path = self.notes_dir.join(&new_name);
        doc.notes[pos].file_name = new_name.clone();
        doc.notes[pos].meta.title = new_title;
        if target_path.exists() {
            doc.notes[pos].file_id = read_file_id(&target_path);
        } else {
            doc.notes[pos].file_id = None;
        }
        let meta = doc.notes[pos].meta.clone();
        meta_store.save_document(&doc)?;

        match fs::read_to_string(&target_path) {
            Ok(content) => Ok(Some(Note { meta, content })),
            Err(err) if err.kind() == ErrorKind::NotFound => Ok(None),
            Err(err) => Err(CoreError::Io(err)),
        }
    }

    pub fn list_notes(&self) -> Result<Vec<Note>, CoreError> {
        self.sync_directory()?;
        let records = self.load_document()?.notes;
        let mut notes = Vec::with_capacity(records.len());
        for record in records {
            let path = self.notes_dir.join(&record.file_name);
            let Ok(content) = fs::read_to_string(&path) else {
                continue;
            };
            notes.push(Note {
                meta: record.meta,
                content,
            });
        }
        notes.sort_by(|a, b| b.meta.updated_at.cmp(&a.meta.updated_at));
        Ok(notes)
    }

    /// Strict variant of `list_notes` for cloud sync:
    /// - Known non-UTF-8 files are skipped and reported in the returned `HashSet<String>`.
    /// - Any other read failure (such as a Windows sharing lock) aborts with `Err` so sync
    ///   never mistakes an unreadable file for a deleted note.
    pub fn list_notes_strict(&self) -> Result<(Vec<Note>, HashSet<String>), CoreError> {
        let report = self.sync_directory()?;
        let mut unreadable_ids = report.unreadable_note_ids;
        let records = self.load_document()?.notes;
        let mut notes = Vec::with_capacity(records.len());
        for record in records {
            if unreadable_ids.contains(&record.meta.id) {
                continue;
            }
            let path = self.notes_dir.join(&record.file_name);
            match read_string_for_scan(&path)? {
                ScanReadResult::Content(content) => {
                    notes.push(Note {
                        meta: record.meta,
                        content,
                    });
                }
                ScanReadResult::NotFound => continue,
                ScanReadResult::InvalidUtf8(_) => {
                    unreadable_ids.insert(record.meta.id);
                    continue;
                }
            }
        }
        notes.sort_by(|a, b| b.meta.updated_at.cmp(&a.meta.updated_at));
        Ok((notes, unreadable_ids))
    }

    pub fn get_note(&self, id: &str) -> Result<Note, CoreError> {
        validate_note_id(id)?;
        self.sync_directory()?;
        let records = self.load_document()?.notes;
        let pos = find_record_index(&records, id)?;
        let record = &records[pos];
        let content = read_note_file(&self.notes_dir.join(&record.file_name), id)?;
        Ok(Note {
            meta: record.meta.clone(),
            content,
        })
    }

    pub fn create_note(&self, input: Option<CreateNoteInput>) -> Result<Note, CoreError> {
        self.create_note_with_default_prefix(input, "新便签")
    }

    pub fn create_note_with_default_prefix(
        &self,
        input: Option<CreateNoteInput>,
        default_title_prefix: &str,
    ) -> Result<Note, CoreError> {
        let input = input.unwrap_or_default();
        self.sync_directory()?;
        let mut doc = self.load_document()?;

        let title = match input.title.as_deref() {
            Some(title) => {
                validate_title(title)?;
                let file_name = format_file_name(title);
                let duplicate = doc.notes.iter().any(|r| {
                    r.meta.title == title
                        || r.file_name == file_name
                        || name_conflicts(&r.meta.title, title)
                        || name_conflicts(&r.file_name, &file_name)
                }) || self.notes_dir.join(&file_name).exists();
                if duplicate {
                    return Err(CoreError::DuplicateTitle(title.to_string()));
                }
                title.to_string()
            }
            None => self.next_auto_title_with_prefix(&doc.notes, default_title_prefix),
        };

        let id = Uuid::new_v4().to_string();
        let mut meta = NoteMeta::new_with_title(id, title.clone());

        if let Some(width) = input.width {
            meta.width = width;
        }
        if let Some(height) = input.height {
            meta.height = height;
        }

        if let Some(anchor_id) = input.anchor_note_id.as_deref() {
            if let Some(anchor) = doc
                .notes
                .iter()
                .find(|record| record.meta.id == anchor_id)
                .map(|record| record.meta.clone())
            {
                match anchor.dock_edge {
                    Some(DockEdge::Right) => {
                        let aligned_x = anchor
                            .x
                            .min(anchor.x + anchor.width - meta.width);
                        meta.x = aligned_x - 28.0;
                        meta.y = anchor.y + 28.0;
                    }
                    Some(DockEdge::Left) => {
                        meta.x = anchor.x + 28.0;
                        meta.y = anchor.y + 28.0;
                    }
                    Some(DockEdge::Top) => {
                        meta.x = anchor.x + 28.0;
                        meta.y = anchor.y + 40.0;
                    }
                    None => {
                        meta.x = anchor.x + 28.0;
                        meta.y = anchor.y + 28.0;
                    }
                }
                if input.color.is_none() {
                    meta.color = anchor.color;
                }
            }
        }

        if let Some(color) = input.color {
            meta.color = color;
        }
        if let Some(x) = input.x {
            meta.x = x;
        }
        if let Some(y) = input.y {
            meta.y = y;
        }
        if let Some(pinned) = input.pinned {
            meta.pinned = pinned;
        }
        if let Some(starred) = input.starred {
            meta.starred = starred;
        }
        if let Some(mcp_visible) = input.mcp_visible {
            meta.mcp_visible = mcp_visible;
        }
        meta.dock_edge = input.dock_edge;

        let content = input.content.unwrap_or_default();
        let file_name = format_file_name(&title);
        let path = self.notes_dir.join(&file_name);
        atomic_write(&path, content.as_bytes())?;
        let file_id = read_file_id(&path);
        let hash = content_hash(&content);

        let note = Note {
            meta: meta.clone(),
            content,
        };
        doc.notes.push(NoteRecord {
            meta,
            file_name,
            file_id,
            content_hash: hash,
        });
        self.save_document(&doc)?;
        Ok(note)
    }

    fn next_auto_title_with_prefix(&self, records: &[NoteRecord], prefix: &str) -> String {
        let prefix = if prefix.trim().is_empty() {
            "新便签"
        } else {
            prefix.trim()
        };
        let mut index = 1u64;
        loop {
            let candidate = format!("{prefix} {index}");
            let file_name = format_file_name(&candidate);
            let tracked = records.iter().any(|record| {
                record.meta.title == candidate
                    || record.file_name == file_name
                    || name_conflicts(&record.meta.title, &candidate)
                    || name_conflicts(&record.file_name, &file_name)
            });
            if !tracked && !self.notes_dir.join(&file_name).exists() {
                return candidate;
            }
            index += 1;
        }
    }

    /// Saves the given note as pure Markdown and updates its external metadata record.
    pub fn save_note(&self, note: &Note) -> Result<Note, CoreError> {
        validate_note_id(&note.meta.id)?;
        self.sync_directory()?;
        let mut doc = self.load_document()?;
        let title = if note.meta.title.is_empty() {
            note.meta.id.clone()
        } else {
            note.meta.title.clone()
        };
        validate_title(&title)?;
        let file_name = format_file_name(&title);

        if let Some(pos) = doc.notes.iter().position(|r| r.meta.id == note.meta.id) {
            let old_file_name = doc.notes[pos].file_name.clone();
            if doc.notes.iter().enumerate().any(|(idx, record)| {
                idx != pos
                    && (name_conflicts(&record.file_name, &file_name)
                        || name_conflicts(&record.meta.title, &title))
            }) {
                return Err(CoreError::DuplicateTitle(title));
            }
            let target_path = self.notes_dir.join(&file_name);
            let case_only_same =
                old_file_name != file_name && name_conflicts(&old_file_name, &file_name);
            if old_file_name != file_name && !case_only_same && target_path.exists() {
                return Err(CoreError::DuplicateTitle(title));
            }
            if old_file_name != file_name {
                let old_path = self.notes_dir.join(&old_file_name);
                if old_path.exists() {
                    self.rename_file_on_disk(&old_path, &target_path, case_only_same)?;
                }
            }
            atomic_write(&target_path, note.content.as_bytes())?;
            let new_file_id = read_file_id(&target_path);
            let mut new_meta = note.meta.clone();
            new_meta.title = title;
            doc.notes[pos] = NoteRecord {
                meta: new_meta.clone(),
                file_name,
                file_id: new_file_id,
                content_hash: content_hash(&note.content),
            };
            self.save_document(&doc)?;
            Ok(Note {
                meta: new_meta,
                content: note.content.clone(),
            })
        } else {
            if doc.notes.iter().any(|record| {
                name_conflicts(&record.file_name, &file_name)
                    || name_conflicts(&record.meta.title, &title)
            }) || self.notes_dir.join(&file_name).exists()
            {
                return Err(CoreError::DuplicateTitle(title));
            }
            let mut new_meta = note.meta.clone();
            new_meta.title = title;
            let path = self.notes_dir.join(&file_name);
            atomic_write(&path, note.content.as_bytes())?;
            let new_file_id = read_file_id(&path);
            doc.notes.push(NoteRecord {
                meta: new_meta.clone(),
                file_name,
                file_id: new_file_id,
                content_hash: content_hash(&note.content),
            });
            self.save_document(&doc)?;
            Ok(Note {
                meta: new_meta,
                content: note.content.clone(),
            })
        }
    }

    /// Loads `.daynote/meta.json` and locates `id` without triggering a full O(N)
    /// directory scan. Falls back to `sync_directory()` only when the note is missing
    /// from the index or (when `require_file` is true) its backing `.md` file moved.
    fn load_document_for_record(
        &self,
        id: &str,
        require_file: bool,
    ) -> Result<(MetaDocument, usize), CoreError> {
        let doc = self.load_document()?;
        if let Ok(pos) = find_record_index(&doc.notes, id) {
            if !require_file || self.notes_dir.join(&doc.notes[pos].file_name).exists() {
                return Ok((doc, pos));
            }
        }
        self.sync_directory()?;
        let doc = self.load_document()?;
        let pos = find_record_index(&doc.notes, id)?;
        Ok((doc, pos))
    }

    /// Loads `.daynote/meta.json` and locates tab group `group_id` without a full
    /// directory scan unless the group is missing from the index.
    fn load_document_for_group(
        &self,
        group_id: &str,
    ) -> Result<(MetaDocument, usize), CoreError> {
        let doc = self.load_document()?;
        if let Ok(pos) = find_group_index(&doc.groups, group_id) {
            return Ok((doc, pos));
        }
        self.sync_directory()?;
        let doc = self.load_document()?;
        let pos = find_group_index(&doc.groups, group_id)?;
        Ok((doc, pos))
    }

    /// Updates content and/or UI metadata. UI-only changes touch `.daynote/meta.json`
    /// only; the Markdown file is rewritten solely when `patch.content` actually changes.
    pub fn patch_note(&self, id: &str, patch: NotePatch) -> Result<Note, CoreError> {
        validate_note_id(id)?;
        let (mut doc, pos) = self.load_document_for_record(id, true)?;
        let file_name = doc.notes[pos].file_name.clone();
        let path = self.notes_dir.join(&file_name);
        let mut content = read_note_file(&path, id)?;
        let old_content = content.clone();
        if let Some(new_content) = patch.content {
            content = new_content;
        }
        let content_changed = content != old_content;

        {
            let meta = &mut doc.notes[pos].meta;
            if let Some(color) = patch.color {
                meta.color = color;
            }
            if let Some(x) = patch.x {
                meta.x = x;
            }
            if let Some(y) = patch.y {
                meta.y = y;
            }
            if let Some(width) = patch.width {
                meta.width = width;
            }
            if let Some(height) = patch.height {
                meta.height = height;
            }
            if let Some(pinned) = patch.pinned {
                meta.pinned = pinned;
            }
            if let Some(starred) = patch.starred {
                meta.starred = starred;
            }
            if let Some(mcp_visible) = patch.mcp_visible {
                meta.mcp_visible = mcp_visible;
            }
            if let Some(collapsed) = patch.collapsed {
                meta.collapsed = collapsed;
            }
            if let Some(visible) = patch.visible {
                meta.visible = visible;
            }
            if let Some(folded_headings) = patch.folded_headings {
                meta.folded_headings = folded_headings;
            }
            meta.updated_at = Utc::now();
        }

        if content_changed {
            atomic_write(&path, content.as_bytes())?;
            doc.notes[pos].content_hash = content_hash(&content);
            doc.notes[pos].file_id = read_file_id(&path);
        }
        let result_meta = doc.notes[pos].meta.clone();
        self.save_document(&doc)?;
        Ok(Note {
            meta: result_meta,
            content,
        })
    }

    /// Renames the note file and updates external metadata. Pure case-only renames
    /// (for example `abc` -> `ABC`) are allowed on case-insensitive filesystems.
    pub fn rename_note(&self, id: &str, new_title: &str) -> Result<Note, CoreError> {
        validate_note_id(id)?;
        validate_title(new_title)?;
        self.sync_directory()?;
        let mut doc = self.load_document()?;
        let pos = find_record_index(&doc.notes, id)?;
        let old_title = doc.notes[pos].meta.title.clone();
        let old_file_name = doc.notes[pos].file_name.clone();
        if new_title == old_title {
            let content = read_note_file(&self.notes_dir.join(&old_file_name), id)?;
            return Ok(Note {
                meta: doc.notes[pos].meta.clone(),
                content,
            });
        }

        let new_file_name = format_file_name(new_title);
        if doc.notes.iter().enumerate().any(|(idx, record)| {
            idx != pos
                && (record.meta.title == new_title
                    || record.file_name == new_file_name
                    || name_conflicts(&record.meta.title, new_title)
                    || name_conflicts(&record.file_name, &new_file_name))
        }) {
            return Err(CoreError::DuplicateTitle(new_title.to_string()));
        }

        let old_path = self.notes_dir.join(&old_file_name);
        let new_path = self.notes_dir.join(&new_file_name);
        if !old_path.exists() {
            return Err(CoreError::NotFound(id.to_string()));
        }
        let case_only_change =
            old_file_name != new_file_name && name_conflicts(&old_file_name, &new_file_name);
        if new_path.exists() && !case_only_change {
            return Err(CoreError::DuplicateTitle(new_title.to_string()));
        }

        self.rename_file_on_disk(&old_path, &new_path, case_only_change)?;
        doc.notes[pos].file_name = new_file_name;
        doc.notes[pos].meta.title = new_title.to_string();
        doc.notes[pos].meta.updated_at = Utc::now();
        doc.notes[pos].file_id = read_file_id(&new_path);
        let meta = doc.notes[pos].meta.clone();
        self.save_document(&doc)?;
        let content = read_note_file(&new_path, id)?;
        Ok(Note { meta, content })
    }

    /// Updates persisted window geometry without touching note Markdown files.
    pub fn set_geometry(
        &self,
        id: &str,
        x: f64,
        y: f64,
        width: f64,
        height: Option<f64>,
    ) -> Result<Note, CoreError> {
        validate_note_id(id)?;
        let (mut doc, pos) = self.load_document_for_record(id, false)?;
        doc.notes[pos].meta.x = x;
        doc.notes[pos].meta.y = y;
        doc.notes[pos].meta.width = width;
        if let Some(height) = height {
            doc.notes[pos].meta.height = height;
        }
        let meta = doc.notes[pos].meta.clone();
        let file_name = doc.notes[pos].file_name.clone();
        self.save_document(&doc)?;
        let content = read_note_file(&self.notes_dir.join(&file_name), id)?;
        Ok(Note { meta, content })
    }

    /// Backwards-compatible alias for `set_geometry`.
    pub fn update_geometry(
        &self,
        id: &str,
        x: f64,
        y: f64,
        width: f64,
        height: Option<f64>,
    ) -> Result<Note, CoreError> {
        self.set_geometry(id, x, y, width, height)
    }

    /// Explicitly sets or clears `dock_edge` without touching the Markdown file.
    pub fn set_dock_edge(
        &self,
        id: &str,
        dock_edge: Option<DockEdge>,
    ) -> Result<Note, CoreError> {
        validate_note_id(id)?;
        let (mut doc, pos) = self.load_document_for_record(id, false)?;
        doc.notes[pos].meta.dock_edge = dock_edge;
        let meta = doc.notes[pos].meta.clone();
        let file_name = doc.notes[pos].file_name.clone();
        self.save_document(&doc)?;
        let content = read_note_file(&self.notes_dir.join(&file_name), id)?;
        Ok(Note { meta, content })
    }

    pub fn delete_note(&self, id: &str) -> Result<(), CoreError> {
        validate_note_id(id)?;
        self.sync_directory()?;
        let mut doc = self.load_document()?;
        let pos = find_record_index(&doc.notes, id)?;
        let file_name = doc.notes[pos].file_name.clone();
        let path = self.notes_dir.join(&file_name);
        if !path.exists() {
            return Err(CoreError::NotFound(id.to_string()));
        }
        match fs::remove_file(&path) {
            Ok(()) => {}
            Err(err) if err.kind() == ErrorKind::NotFound => {
                return Err(CoreError::NotFound(id.to_string()));
            }
            Err(err) => return Err(CoreError::Io(err)),
        }
        doc.notes.remove(pos);
        normalize_groups(&mut doc.notes, &mut doc.groups);
        self.save_document(&doc)?;
        Ok(())
    }

    pub fn ensure_welcome_note(&self) -> Result<Vec<Note>, CoreError> {
        self.ensure_welcome_note_with_locale(false)
    }

    pub fn ensure_welcome_note_with_locale(&self, is_en: bool) -> Result<Vec<Note>, CoreError> {
        let existing = self.list_notes()?;
        if !existing.is_empty() {
            return Ok(existing);
        }
        let (title, content) = if is_en {
            (WELCOME_NOTE_TITLE_EN, WELCOME_NOTE_CONTENT_EN)
        } else {
            (WELCOME_NOTE_TITLE, WELCOME_NOTE_CONTENT)
        };
        let welcome = self.create_note(Some(CreateNoteInput {
            title: Some(title.to_string()),
            color: Some(NoteColor::Yellow),
            content: Some(content.to_string()),
            ..Default::default()
        }))?;
        Ok(vec![welcome])
    }

    /// Switches to another notes directory. `SwitchOnly` just opens and syncs the target;
    /// `Migrate` copies notes and UI metadata into the target (resolving filename conflicts
    /// with ` (1)` / ` (2)` suffixes), writes the merged target metadata, and only then
    /// removes the migrated Markdown files from the old directory.
    pub fn migrate_to_dir(
        &self,
        target_dir: PathBuf,
        mode: DirectorySwitchMode,
    ) -> Result<NoteStore, CoreError> {
        fs::create_dir_all(&target_dir)?;
        let source_canonical = fs::canonicalize(&self.notes_dir)?;
        let target_canonical = fs::canonicalize(&target_dir)?;
        if source_canonical == target_canonical {
            return Err(CoreError::Io(std::io::Error::new(
                ErrorKind::InvalidInput,
                "target directory is the same as the current notes directory",
            )));
        }
        ensure_writable_dir(&target_dir)?;

        match mode {
            DirectorySwitchMode::SwitchOnly => {
                let store = NoteStore::new(target_dir)?;
                store.sync_directory()?;
                Ok(store)
            }
            DirectorySwitchMode::Migrate => {
                self.sync_directory()?;
                let source_doc = self.load_document()?;
                let target_store = NoteStore::new(target_dir.clone())?;
                let mut target_doc = target_store.load_document()?;
                let mut used_file_names: Vec<String> = target_doc
                    .notes
                    .iter()
                    .map(|record| record.file_name.clone())
                    .collect();
                let mut used_ids: HashSet<String> = target_doc
                    .notes
                    .iter()
                    .map(|record| record.meta.id.clone())
                    .collect();
                let mut id_remap: HashMap<String, String> = HashMap::new();
                let mut migrated_sources: Vec<PathBuf> = Vec::new();
                let mut migrated_records: Vec<NoteRecord> = Vec::new();
                let asset_renames =
                    migrate_assets_dir(&self.notes_dir, target_store.notes_dir())?;

                for source in &source_doc.notes {
                    let source_path = self.notes_dir.join(&source.file_name);
                    if !source_path.is_file() {
                        continue;
                    }
                    let raw_bytes = fs::read(&source_path)?;
                    let mut content_text = String::from_utf8(raw_bytes).map_err(|err| {
                        CoreError::Io(std::io::Error::new(ErrorKind::InvalidData, err))
                    })?;
                    if !asset_renames.is_empty() {
                        content_text = rewrite_migrated_asset_refs(&content_text, &asset_renames);
                    }
                    let bytes = content_text.as_bytes().to_vec();

                    let base_title = if source.meta.title.is_empty() {
                        title_from_file_name(&source.file_name)
                    } else {
                        source.meta.title.clone()
                    };
                    let mut candidate_title = base_title.clone();
                    let mut suffix = 1u64;
                    loop {
                        let candidate_file_name = format_file_name(&candidate_title);
                        let conflict = used_file_names
                            .iter()
                            .any(|name| name_conflicts(name, &candidate_file_name))
                            || target_dir.join(&candidate_file_name).exists();
                        if !conflict {
                            break;
                        }
                        candidate_title = format!("{base_title} ({suffix})");
                        suffix += 1;
                    }

                    let new_file_name = format_file_name(&candidate_title);
                    let dest_path = target_dir.join(&new_file_name);
                    atomic_write(&dest_path, &bytes)?;
                    let written = fs::read(&dest_path)?;
                    if written != bytes {
                        let _ = fs::remove_file(&dest_path);
                        return Err(CoreError::Io(std::io::Error::new(
                            ErrorKind::InvalidData,
                            "copied note content verification failed",
                        )));
                    }
                    let new_file_id = read_file_id(&dest_path);
                    let mut meta = source.meta.clone();
                    let old_id = meta.id.clone();
                    if used_ids.contains(&meta.id) {
                        meta.id = generate_unique_id(&mut used_ids);
                    } else {
                        used_ids.insert(meta.id.clone());
                    }
                    id_remap.insert(old_id, meta.id.clone());
                    meta.title = candidate_title;
                    migrated_records.push(NoteRecord {
                        meta,
                        file_name: new_file_name.clone(),
                        file_id: new_file_id,
                        content_hash: content_hash(&content_text),
                    });
                    used_file_names.push(new_file_name);
                    migrated_sources.push(source_path);
                }

                let mut used_group_ids: HashSet<String> = target_doc
                    .groups
                    .iter()
                    .map(|group| group.id.clone())
                    .collect();
                for mut group in source_doc.groups {
                    if used_group_ids.contains(&group.id) {
                        group.id = generate_unique_id(&mut used_group_ids);
                    } else {
                        used_group_ids.insert(group.id.clone());
                    }
                    group.note_ids = group
                        .note_ids
                        .into_iter()
                        .filter_map(|id| id_remap.get(&id).cloned())
                        .collect();
                    group.active_note_id = id_remap
                        .get(&group.active_note_id)
                        .cloned()
                        .unwrap_or_default();
                    target_doc.groups.push(group);
                }

                target_doc.notes.extend(migrated_records);
                normalize_groups(&mut target_doc.notes, &mut target_doc.groups);
                target_store.save_document(&target_doc)?;

                for source_path in migrated_sources {
                    if source_path.exists() {
                        match fs::remove_file(&source_path) {
                            Ok(()) => {}
                            Err(err) if err.kind() == ErrorKind::NotFound => {}
                            Err(err) => return Err(CoreError::Io(err)),
                        }
                    }
                }
                Ok(target_store)
            }
        }
    }

    pub fn find_note_by_title(&self, title: &str) -> Result<Option<Note>, CoreError> {
        let trimmed = title.trim();
        if trimmed.is_empty() {
            return Ok(None);
        }
        self.sync_directory()?;
        let records = self.load_document()?.notes;
        let matched = records
            .iter()
            .find(|r| r.meta.title.eq_ignore_ascii_case(trimmed) || r.meta.title.to_lowercase() == trimmed.to_lowercase());
        let Some(record) = matched else {
            return Ok(None);
        };
        let content = read_note_file(&self.notes_dir.join(&record.file_name), &record.meta.id)?;
        Ok(Some(Note {
            meta: record.meta.clone(),
            content,
        }))
    }

    pub fn list_tab_groups(&self) -> Result<Vec<TabGroupMeta>, CoreError> {
        self.sync_directory()?;
        Ok(self.load_document()?.groups)
    }

    pub fn get_tab_group(&self, group_id: &str) -> Result<TabGroupMeta, CoreError> {
        validate_note_id(group_id)?;
        self.sync_directory()?;
        let doc = self.load_document()?;
        let pos = find_group_index(&doc.groups, group_id)?;
        Ok(doc.groups[pos].clone())
    }

    pub fn find_group_for_note(&self, note_id: &str) -> Result<Option<TabGroupMeta>, CoreError> {
        validate_note_id(note_id)?;
        self.sync_directory()?;
        let doc = self.load_document()?;
        Ok(doc
            .groups
            .into_iter()
            .find(|group| group.note_ids.iter().any(|id| id == note_id)))
    }

    pub fn merge_into_group(
        &self,
        target_note_or_group_id: &str,
        source_note_ids: &[String],
        activate_note_id: Option<&str>,
    ) -> Result<TabGroupMeta, CoreError> {
        self.merge_into_group_with_slots(
            target_note_or_group_id,
            source_note_ids,
            activate_note_id,
            None,
        )
    }

    pub fn merge_into_group_with_slots(
        &self,
        target_note_or_group_id: &str,
        source_note_ids: &[String],
        activate_note_id: Option<&str>,
        visible_slots: Option<usize>,
    ) -> Result<TabGroupMeta, CoreError> {
        validate_note_id(target_note_or_group_id)?;
        for src_id in source_note_ids {
            validate_note_id(src_id)?;
        }
        if let Some(active_id) = activate_note_id {
            validate_note_id(active_id)?;
        }

        self.sync_directory()?;
        let mut doc = self.load_document()?;

        // Verify all source notes exist.
        for src_id in source_note_ids {
            find_record_index(&doc.notes, src_id)?;
        }

        // Resolve target: existing group id, note inside an existing group, or standalone note.
        let now = Utc::now();
        let target_group_id = if let Some(group) = doc
            .groups
            .iter()
            .find(|g| g.id == target_note_or_group_id)
        {
            group.id.clone()
        } else if let Some(group) = doc
            .groups
            .iter()
            .find(|g| g.note_ids.iter().any(|id| id == target_note_or_group_id))
        {
            group.id.clone()
        } else {
            let note_pos = find_record_index(&doc.notes, target_note_or_group_id)?;
            let target_meta = doc.notes[note_pos].meta.clone();
            let mut used_group_ids: HashSet<String> =
                doc.groups.iter().map(|g| g.id.clone()).collect();
            let new_group_id = generate_unique_id(&mut used_group_ids);
            doc.groups.push(TabGroupMeta {
                id: new_group_id.clone(),
                note_ids: vec![target_meta.id.clone()],
                active_note_id: target_meta.id.clone(),
                x: target_meta.x,
                y: target_meta.y,
                width: target_meta.width,
                height: target_meta.height,
                pinned: target_meta.pinned,
                collapsed: target_meta.collapsed,
                visible: target_meta.visible,
                dock_edge: target_meta.dock_edge,
                created_at: now,
                updated_at: now,
            });
            new_group_id
        };

        // Collect deduplicated source note ids that are not already in target group.
        let target_pos = find_group_index(&doc.groups, &target_group_id)?;
        let mut seen: HashSet<String> = doc.groups[target_pos].note_ids.iter().cloned().collect();
        let mut to_append: Vec<String> = Vec::new();
        for src_id in source_note_ids {
            if seen.insert(src_id.clone()) {
                to_append.push(src_id.clone());
            }
        }

        if doc.groups[target_pos].note_ids.len() + to_append.len() < 2 {
            return Err(CoreError::Io(std::io::Error::new(
                ErrorKind::InvalidInput,
                "tab group requires at least 2 distinct notes",
            )));
        }

        // Remove moved notes from any other groups they previously belonged to.
        let moved_set: HashSet<&str> = to_append.iter().map(String::as_str).collect();
        for group in &mut doc.groups {
            if group.id == target_group_id {
                continue;
            }
            group
                .note_ids
                .retain(|id| !moved_set.contains(id.as_str()));
        }

        // Append new source notes to target group and apply optional activation.
        let target_group = &mut doc.groups[target_pos];
        target_group.note_ids.extend(to_append);
        if let Some(active_id) = activate_note_id {
            if !target_group.note_ids.iter().any(|id| id == active_id) {
                return Err(CoreError::NotFound(active_id.to_string()));
            }
            let prev_active = target_group.active_note_id.clone();
            if let Some(slots) = visible_slots {
                promote_tab_into_visible_slots(
                    &mut target_group.note_ids,
                    &prev_active,
                    active_id,
                    slots,
                );
            }
            target_group.active_note_id = active_id.to_string();
        }
        target_group.updated_at = now;

        normalize_groups(&mut doc.notes, &mut doc.groups);
        self.save_document(&doc)?;

        let final_pos = find_group_index(&doc.groups, &target_group_id)?;
        Ok(doc.groups[final_pos].clone())
    }

    pub fn activate_group_tab(
        &self,
        group_id: &str,
        note_id: &str,
    ) -> Result<TabGroupMeta, CoreError> {
        self.activate_group_tab_with_slots(group_id, note_id, None)
    }

    pub fn activate_group_tab_with_slots(
        &self,
        group_id: &str,
        note_id: &str,
        visible_slots: Option<usize>,
    ) -> Result<TabGroupMeta, CoreError> {
        validate_note_id(group_id)?;
        validate_note_id(note_id)?;
        self.sync_directory()?;
        let mut doc = self.load_document()?;
        let pos = find_group_index(&doc.groups, group_id)?;
        if !doc.groups[pos].note_ids.iter().any(|id| id == note_id) {
            return Err(CoreError::NotFound(note_id.to_string()));
        }
        let prev_active = doc.groups[pos].active_note_id.clone();
        if let Some(slots) = visible_slots {
            promote_tab_into_visible_slots(
                &mut doc.groups[pos].note_ids,
                &prev_active,
                note_id,
                slots,
            );
        }
        doc.groups[pos].active_note_id = note_id.to_string();
        doc.groups[pos].updated_at = Utc::now();
        let updated = doc.groups[pos].clone();
        self.save_document(&doc)?;
        Ok(updated)
    }

    pub fn reorder_group_tabs(
        &self,
        group_id: &str,
        ordered_note_ids: &[String],
    ) -> Result<TabGroupMeta, CoreError> {
        validate_note_id(group_id)?;
        self.sync_directory()?;
        let mut doc = self.load_document()?;
        let pos = find_group_index(&doc.groups, group_id)?;
        let existing_set: HashSet<&str> = doc.groups[pos]
            .note_ids
            .iter()
            .map(String::as_str)
            .collect();
        let incoming_set: HashSet<&str> = ordered_note_ids.iter().map(String::as_str).collect();
        if ordered_note_ids.len() != doc.groups[pos].note_ids.len()
            || incoming_set.len() != ordered_note_ids.len()
            || incoming_set != existing_set
        {
            return Err(CoreError::Io(std::io::Error::new(
                ErrorKind::InvalidInput,
                "ordered_note_ids must contain the exact same set of note ids",
            )));
        }

        doc.groups[pos].note_ids = ordered_note_ids.to_vec();
        let active_pos = doc.groups[pos]
            .note_ids
            .iter()
            .position(|id| id == &doc.groups[pos].active_note_id);
        if active_pos.is_none() {
            doc.groups[pos].active_note_id = doc.groups[pos].note_ids[0].clone();
        }
        doc.groups[pos].updated_at = Utc::now();
        let updated = doc.groups[pos].clone();
        self.save_document(&doc)?;
        Ok(updated)
    }

    pub fn detach_note_from_group(
        &self,
        group_id: &str,
        note_id: &str,
        new_x: Option<f64>,
        new_y: Option<f64>,
        visible: bool,
    ) -> Result<DetachTabOutcome, CoreError> {
        validate_note_id(group_id)?;
        validate_note_id(note_id)?;
        self.sync_directory()?;
        let mut doc = self.load_document()?;
        let group_pos = find_group_index(&doc.groups, group_id)?;
        let Some(tab_pos) = doc.groups[group_pos]
            .note_ids
            .iter()
            .position(|id| id == note_id)
        else {
            return Err(CoreError::NotFound(note_id.to_string()));
        };

        let group_x = doc.groups[group_pos].x;
        let group_y = doc.groups[group_pos].y;
        let now = Utc::now();

        doc.groups[group_pos].note_ids.remove(tab_pos);

        // Update detached note metadata.
        let detached_rec_pos = find_record_index(&doc.notes, note_id)?;
        {
            let meta = &mut doc.notes[detached_rec_pos].meta;
            meta.x = new_x.unwrap_or(group_x + 24.0);
            meta.y = new_y.unwrap_or(group_y + 24.0);
            meta.visible = visible;
            meta.dock_edge = None;
            meta.collapsed = false;
            meta.updated_at = now;
        }

        let dissolved_note_id = match doc.groups[group_pos].note_ids.len() {
            0 => {
                doc.groups.remove(group_pos);
                None
            }
            1 => {
                let group = doc.groups.remove(group_pos);
                let remaining_id = group.note_ids[0].clone();
                if let Some(rec) = doc.notes.iter_mut().find(|r| r.meta.id == remaining_id) {
                    apply_group_state_to_note(&group, &mut rec.meta);
                    rec.meta.updated_at = now;
                }
                Some(remaining_id)
            }
            _ => {
                let group = &mut doc.groups[group_pos];
                if group.active_note_id == note_id
                    || !group.note_ids.iter().any(|id| id == &group.active_note_id)
                {
                    group.active_note_id = group.note_ids[0].clone();
                }
                group.updated_at = now;
                None
            }
        };

        normalize_groups(&mut doc.notes, &mut doc.groups);
        self.save_document(&doc)?;

        let detached_rec = &doc.notes[find_record_index(&doc.notes, note_id)?];
        let detached_content = read_note_file(
            &self.notes_dir.join(&detached_rec.file_name),
            &detached_rec.meta.id,
        )?;
        let detached_note = Note {
            meta: detached_rec.meta.clone(),
            content: detached_content,
        };

        let dissolved_note = match dissolved_note_id {
            Some(rem_id) => {
                let rem_rec = &doc.notes[find_record_index(&doc.notes, &rem_id)?];
                let rem_content = read_note_file(
                    &self.notes_dir.join(&rem_rec.file_name),
                    &rem_rec.meta.id,
                )?;
                Some(Note {
                    meta: rem_rec.meta.clone(),
                    content: rem_content,
                })
            }
            None => None,
        };

        let remaining_group = doc
            .groups
            .iter()
            .find(|g| g.id == group_id)
            .cloned();

        Ok(DetachTabOutcome {
            detached_note,
            remaining_group,
            dissolved_note,
        })
    }

    pub fn patch_tab_group(
        &self,
        group_id: &str,
        patch: TabGroupPatch,
    ) -> Result<TabGroupMeta, CoreError> {
        validate_note_id(group_id)?;
        let (mut doc, pos) = self.load_document_for_group(group_id)?;

        {
            let group = &mut doc.groups[pos];
            if let Some(x) = patch.x {
                group.x = x;
            }
            if let Some(y) = patch.y {
                group.y = y;
            }
            if let Some(width) = patch.width {
                group.width = width;
            }
            if let Some(height) = patch.height {
                group.height = height;
            }
            if let Some(pinned) = patch.pinned {
                group.pinned = pinned;
            }
            if let Some(collapsed) = patch.collapsed {
                group.collapsed = collapsed;
            }
            if let Some(visible) = patch.visible {
                group.visible = visible;
            }
            if let Some(dock_edge) = patch.dock_edge {
                group.dock_edge = dock_edge;
            }
            if let Some(active_note_id) = patch.active_note_id {
                if !group.note_ids.iter().any(|id| id == &active_note_id) {
                    return Err(CoreError::NotFound(active_note_id));
                }
                group.active_note_id = active_note_id;
            }
            group.updated_at = Utc::now();
        }

        normalize_groups(&mut doc.notes, &mut doc.groups);
        self.save_document(&doc)?;
        let final_pos = find_group_index(&doc.groups, group_id)?;
        Ok(doc.groups[final_pos].clone())
    }

    pub fn set_tab_group_geometry(
        &self,
        group_id: &str,
        x: f64,
        y: f64,
        width: f64,
        height: f64,
    ) -> Result<TabGroupMeta, CoreError> {
        self.patch_tab_group(
            group_id,
            TabGroupPatch {
                x: Some(x),
                y: Some(y),
                width: Some(width),
                height: Some(height),
                ..Default::default()
            },
        )
    }

    pub fn set_tab_group_dock_edge(
        &self,
        group_id: &str,
        edge: Option<DockEdge>,
    ) -> Result<TabGroupMeta, CoreError> {
        self.patch_tab_group(
            group_id,
            TabGroupPatch {
                dock_edge: Some(edge),
                ..Default::default()
            },
        )
    }

    pub fn save_image_asset(
        &self,
        mime_type: &str,
        bytes: &[u8],
    ) -> Result<(String, String), CoreError> {
        const MAX_IMAGE_BYTES: usize = 20 * 1024 * 1024;
        if bytes.is_empty() {
            return Err(CoreError::EmptyImage);
        }
        if bytes.len() > MAX_IMAGE_BYTES {
            return Err(CoreError::ImageTooLarge);
        }
        let ext = extension_for_image_mime(mime_type)
            .ok_or_else(|| CoreError::UnsupportedImageFormat(mime_type.to_string()))?;
        let assets_dir = self.notes_dir.join("assets");
        fs::create_dir_all(&assets_dir)?;

        let digest = sha256_hex(bytes);
        let preferred_name = format!("img-{}.{ext}", &digest[..16]);
        let preferred_path = assets_dir.join(&preferred_name);

        // 1. Reuse preferred fingerprint file if it already exists with identical content.
        if preferred_path.is_file() {
            if let Ok(existing) = fs::read(&preferred_path) {
                if sha256_hex(&existing) == digest {
                    return Ok((format!("assets/{preferred_name}"), preferred_name));
                }
            }
        }

        // 2. Deduplicate against any existing asset file in `assets/` with the same SHA-256.
        if let Ok(entries) = fs::read_dir(&assets_dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if !path.is_file() {
                    continue;
                }
                if let Ok(meta) = entry.metadata() {
                    if meta.len() != bytes.len() as u64 {
                        continue;
                    }
                }
                if let Ok(existing) = fs::read(&path) {
                    if sha256_hex(&existing) == digest {
                        if let Some(existing_name) = path.file_name().and_then(|n| n.to_str()) {
                            return Ok((
                                format!("assets/{existing_name}"),
                                existing_name.to_string(),
                            ));
                        }
                    }
                }
            }
        }

        // 3. Avoid overwriting a colliding prefix (extremely unlikely) by extending hash length.
        let file_name = if preferred_path.exists() {
            format!("img-{}.{ext}", &digest[..32])
        } else {
            preferred_name
        };
        let target_path = assets_dir.join(&file_name);
        atomic_write(&target_path, bytes)?;

        Ok((format!("assets/{file_name}"), file_name))
    }

    pub fn read_image_asset(&self, rel_path: &str) -> Result<(String, Vec<u8>), CoreError> {
        const MAX_IMAGE_BYTES: u64 = 20 * 1024 * 1024;
        let sanitized = sanitize_relative_asset_path(rel_path)
            .ok_or(CoreError::InvalidImagePath)?;

        let mut candidate = self.notes_dir.join(&sanitized);
        if !candidate.exists() && !sanitized.contains('/') {
            let fallback = self.notes_dir.join("assets").join(&sanitized);
            if fallback.exists() {
                candidate = fallback;
            }
        }

        let canonical_root = fs::canonicalize(&self.notes_dir)?;
        let canonical_target = fs::canonicalize(&candidate)?;
        if !canonical_target.starts_with(&canonical_root) {
            return Err(CoreError::ImagePathOutOfBounds);
        }

        let ext = canonical_target
            .extension()
            .and_then(|s| s.to_str())
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default();
        let mime = mime_for_image_extension(&ext)
            .ok_or(CoreError::UnsupportedImageFileType)?;

        let meta = fs::metadata(&canonical_target)?;
        if meta.len() > MAX_IMAGE_BYTES {
            return Err(CoreError::ImageTooLarge);
        }

        let bytes = fs::read(&canonical_target)?;
        Ok((mime.to_string(), bytes))
    }

    fn rename_file_on_disk(
        &self,
        old_path: &Path,
        new_path: &Path,
        case_only_windows: bool,
    ) -> Result<(), CoreError> {
        match rename_with_retry(old_path, new_path) {
            Ok(()) => Ok(()),
            Err(first_err) => {
                if case_only_windows {
                    let tmp = self.notes_dir.join(format!(
                        ".daynote-rename-{}.tmp",
                        Uuid::new_v4().simple()
                    ));
                    if rename_with_retry(old_path, &tmp).is_ok() {
                        match rename_with_retry(&tmp, new_path) {
                            Ok(()) => return Ok(()),
                            Err(err) => {
                                let _ = rename_with_retry(&tmp, old_path);
                                return Err(CoreError::Io(err));
                            }
                        }
                    }
                }
                Err(CoreError::Io(first_err))
            }
        }
    }
}

fn is_valid_note_id(id: &str) -> bool {
    !id.is_empty()
        && !id.contains('/')
        && !id.contains('\\')
        && !id.contains("..")
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

fn validate_note_id(id: &str) -> Result<(), CoreError> {
    if is_valid_note_id(id) {
        Ok(())
    } else {
        Err(CoreError::InvalidId(id.to_string()))
    }
}

fn is_reserved_device_name(title: &str) -> bool {
    let base = title.split('.').next().unwrap_or(title).trim_end_matches(' ');
    let upper = base.to_ascii_uppercase();
    if matches!(upper.as_str(), "CON" | "PRN" | "AUX" | "NUL") {
        return true;
    }
    for prefix in ["COM", "LPT"] {
        if let Some(rest) = upper.strip_prefix(prefix) {
            if rest.len() == 1 {
                let byte = rest.as_bytes()[0];
                if (b'1'..=b'9').contains(&byte) {
                    return true;
                }
            }
        }
    }
    false
}

/// Validates a note title against DayNote's cross-platform file-naming rules
/// (1:1 aligned with DayNote Cloud `validateNoteTitle`).
pub fn validate_title(title: &str) -> Result<(), CoreError> {
    let invalid = title.is_empty()
        || title.trim().is_empty()
        || title == "."
        || title == ".."
        || title.starts_with('.')
        || title.starts_with(' ')
        || title.ends_with(' ')
        || title.ends_with('.')
        || title.chars().count() > 120
        || title.chars().any(|c| {
            c.is_control()
                || matches!(
                    c,
                    '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|'
                )
        })
        || is_reserved_device_name(title);
    if invalid {
        Err(CoreError::InvalidTitle(title.to_string()))
    } else {
        Ok(())
    }
}

fn format_file_name(title: &str) -> String {
    format!("{title}.md")
}

fn title_from_file_name(file_name: &str) -> String {
    file_name
        .strip_suffix(".md")
        .unwrap_or(file_name)
        .to_string()
}

#[cfg(windows)]
fn name_conflicts(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

#[cfg(not(windows))]
fn name_conflicts(a: &str, b: &str) -> bool {
    a == b
}

fn normalize_record(record: &mut NoteRecord) -> bool {
    let mut changed = false;
    if record.meta.title.is_empty() {
        let title = if !record.file_name.is_empty() {
            title_from_file_name(&record.file_name)
        } else {
            record.meta.id.clone()
        };
        record.meta.title = title;
        changed = true;
    }
    if record.file_name.is_empty() {
        record.file_name = format_file_name(&record.meta.title);
        changed = true;
    }
    changed
}

fn update_record_file_id(record: &mut NoteRecord, file_id: &Option<String>) -> bool {
    if file_id.is_some() || record.file_id.is_none() {
        if record.file_id != *file_id {
            record.file_id = file_id.clone();
            return true;
        }
    }
    false
}

fn find_record_index(records: &[NoteRecord], id: &str) -> Result<usize, CoreError> {
    records
        .iter()
        .position(|record| record.meta.id == id)
        .ok_or_else(|| CoreError::NotFound(id.to_string()))
}

fn find_group_index(groups: &[TabGroupMeta], id: &str) -> Result<usize, CoreError> {
    groups
        .iter()
        .position(|group| group.id == id)
        .ok_or_else(|| CoreError::NotFound(id.to_string()))
}

fn apply_group_state_to_note(group: &TabGroupMeta, meta: &mut NoteMeta) {
    meta.x = group.x;
    meta.y = group.y;
    meta.width = group.width;
    meta.height = group.height;
    meta.pinned = group.pinned;
    meta.collapsed = group.collapsed;
    meta.visible = group.visible;
    meta.dock_edge = group.dock_edge;
}

/// Ensures `target_id` sits within the visible tab slots (`0..visible_slots`).
///
/// - If `target_id` is already inside the visible region, order is kept unchanged.
/// - If `target_id` is in the overflow region (`>= slots`), it moves into the last
///   visible slot (`slots - 1`); when `current_active` occupies that slot, it keeps
///   the previously active tab visible right beside the newly selected tab.
pub fn promote_tab_into_visible_slots(
    note_ids: &mut Vec<String>,
    current_active: &str,
    target_id: &str,
    visible_slots: usize,
) {
    let slots = visible_slots.max(1);
    let Some(pos) = note_ids.iter().position(|id| id == target_id) else {
        return;
    };
    if slots >= note_ids.len() || pos < slots {
        return;
    }
    let target = note_ids.remove(pos);
    if slots == 1 {
        note_ids.insert(0, target);
        return;
    }
    let last_slot = slots - 1;
    if note_ids.get(last_slot).map(String::as_str) == Some(current_active) {
        let displaced = note_ids.remove(last_slot - 1);
        note_ids.insert(last_slot - 1, target);
        note_ids.insert(slots, displaced);
    } else {
        note_ids.insert(last_slot, target);
    }
}

/// Backwards-compatible wrapper around `promote_tab_into_visible_slots` for the
/// legacy two-slot layout.
pub fn promote_tab_into_top_two(
    note_ids: &mut Vec<String>,
    current_active: &str,
    target_id: &str,
) {
    promote_tab_into_visible_slots(note_ids, current_active, target_id, 2);
}

/// Enforces all tab-group invariants against `records`, dissolving 1-note groups
/// back into standalone notes and mirroring `visible`/`dock_edge` onto members.
pub fn normalize_groups(records: &mut [NoteRecord], groups: &mut Vec<TabGroupMeta>) -> bool {
    let mut changed = false;
    let existing_ids: HashSet<String> = records.iter().map(|r| r.meta.id.clone()).collect();
    let mut claimed_note_ids: HashSet<String> = HashSet::new();
    let mut seen_group_ids: HashSet<String> = HashSet::new();
    let mut kept_groups: Vec<TabGroupMeta> = Vec::with_capacity(groups.len());

    for mut group in groups.drain(..) {
        let orig_note_ids = group.note_ids.clone();
        let mut deduped = Vec::with_capacity(group.note_ids.len());
        for note_id in &group.note_ids {
            if existing_ids.contains(note_id) && claimed_note_ids.insert(note_id.clone()) {
                deduped.push(note_id.clone());
            }
        }
        if deduped != orig_note_ids {
            group.note_ids = deduped;
            changed = true;
        }

        match group.note_ids.len() {
            0 => {
                changed = true;
                continue;
            }
            1 => {
                let remaining_id = &group.note_ids[0];
                if let Some(record) = records.iter_mut().find(|r| r.meta.id == *remaining_id) {
                    apply_group_state_to_note(&group, &mut record.meta);
                }
                changed = true;
                continue;
            }
            _ => {}
        }

        if group.id.is_empty() || !seen_group_ids.insert(group.id.clone()) {
            group.id = generate_unique_id(&mut seen_group_ids);
            changed = true;
        }

        if !group.note_ids.iter().any(|id| id == &group.active_note_id) {
            group.active_note_id = group.note_ids[0].clone();
            changed = true;
        }

        for note_id in &group.note_ids {
            if let Some(record) = records.iter_mut().find(|r| r.meta.id == *note_id) {
                if record.meta.visible != group.visible {
                    record.meta.visible = group.visible;
                    changed = true;
                }
                if record.meta.dock_edge != group.dock_edge {
                    record.meta.dock_edge = group.dock_edge;
                    changed = true;
                }
            }
        }

        kept_groups.push(group);
    }

    *groups = kept_groups;
    changed
}

fn generate_unique_id(used: &mut HashSet<String>) -> String {
    loop {
        let id = Uuid::new_v4().to_string();
        if used.insert(id.clone()) {
            return id;
        }
    }
}

fn is_transient_lock_error(err: &std::io::Error) -> bool {
    if err.kind() == ErrorKind::PermissionDenied {
        return true;
    }
    #[cfg(windows)]
    if matches!(err.raw_os_error(), Some(5 | 32 | 33)) {
        // 5 = ERROR_ACCESS_DENIED, 32 = ERROR_SHARING_VIOLATION, 33 = ERROR_LOCK_VIOLATION
        return true;
    }
    false
}

enum ScanReadResult {
    Content(String),
    NotFound,
    InvalidUtf8(String),
}

/// Reads a Markdown file during `scan_disk`.
///
/// - `NotFound` returns `Ok(ScanReadResult::NotFound)` so a concurrently deleted file is safely skipped.
/// - `InvalidData` (non-UTF-8) returns `Ok(ScanReadResult::InvalidUtf8(_))` so scanning continues
///   while preserving any tracked record in `.daynote/meta.json`.
/// - Transient sharing/permission locks are retried up to 3 times with short backoff.
/// - Any persistent read error returns `Err` to abort `sync_directory` without dropping
///   records from `.daynote/meta.json`.
fn read_string_for_scan(path: &Path) -> Result<ScanReadResult, CoreError> {
    const BACKOFF_MS: [u64; 3] = [30, 80, 150];
    let mut attempt = 0usize;
    loop {
        match fs::read_to_string(path) {
            Ok(content) => return Ok(ScanReadResult::Content(content)),
            Err(err) if err.kind() == ErrorKind::NotFound => return Ok(ScanReadResult::NotFound),
            Err(err) if err.kind() == ErrorKind::InvalidData => {
                return Ok(ScanReadResult::InvalidUtf8(err.to_string()));
            }
            Err(err) if is_transient_lock_error(&err) && attempt < BACKOFF_MS.len() => {
                thread::sleep(Duration::from_millis(BACKOFF_MS[attempt]));
                attempt += 1;
            }
            Err(err) => return Err(CoreError::Io(err)),
        }
    }
}

fn read_note_file(path: &Path, id: &str) -> Result<String, CoreError> {
    match read_string_for_scan(path)? {
        ScanReadResult::Content(content) => Ok(content),
        ScanReadResult::NotFound => Err(CoreError::NotFound(id.to_string())),
        ScanReadResult::InvalidUtf8(reason) => Err(CoreError::Io(std::io::Error::new(
            ErrorKind::InvalidData,
            reason,
        ))),
    }
}

fn rename_with_retry(old_path: &Path, new_path: &Path) -> std::io::Result<()> {
    let mut last_err = None;
    for attempt in 0..3 {
        match fs::rename(old_path, new_path) {
            Ok(()) => return Ok(()),
            Err(err) if err.kind() == ErrorKind::PermissionDenied && attempt < 2 => {
                last_err = Some(err);
                thread::sleep(Duration::from_millis(20));
            }
            Err(err) => return Err(err),
        }
    }
    Err(last_err.unwrap_or_else(|| {
        std::io::Error::new(ErrorKind::Other, "failed to rename note file")
    }))
}

fn normalize_event_file_name(name: &str) -> String {
    name.rsplit(|c| c == '/' || c == '\\')
        .next()
        .unwrap_or(name)
        .to_string()
}

fn ensure_writable_dir(dir: &Path) -> Result<(), CoreError> {
    let probe = dir.join(format!(
        ".daynote-write-test-{}.tmp",
        Uuid::new_v4().simple()
    ));
    match fs::write(&probe, b"") {
        Ok(()) => {
            let _ = fs::remove_file(&probe);
            Ok(())
        }
        Err(err) => Err(CoreError::Io(err)),
    }
}

fn extension_for_image_mime(mime_type: &str) -> Option<&'static str> {
    match mime_type.trim().to_ascii_lowercase().as_str() {
        "image/png" => Some("png"),
        "image/jpeg" | "image/jpg" => Some("jpg"),
        "image/webp" => Some("webp"),
        "image/gif" => Some("gif"),
        "image/bmp" => Some("bmp"),
        _ => None,
    }
}

fn mime_for_image_extension(ext: &str) -> Option<&'static str> {
    match ext {
        "png" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        "webp" => Some("image/webp"),
        "gif" => Some("image/gif"),
        "bmp" => Some("image/bmp"),
        "svg" => Some("image/svg+xml"),
        _ => None,
    }
}

fn sanitize_relative_asset_path(raw: &str) -> Option<String> {
    let trimmed = raw.trim().replace('\\', "/");
    let stripped = trimmed.strip_prefix("./").unwrap_or(&trimmed);
    if stripped.is_empty()
        || stripped.starts_with('/')
        || stripped.contains(':')
        || stripped.contains('\0')
    {
        return None;
    }
    let mut clean_parts = Vec::new();
    for part in stripped.split('/') {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." {
            return None;
        }
        clean_parts.push(part);
    }
    if clean_parts.is_empty() {
        return None;
    }
    Some(clean_parts.join("/"))
}

fn rewrite_migrated_asset_refs(
    content: &str,
    asset_renames: &HashMap<String, String>,
) -> String {
    let mut updated = content.to_string();
    for (old_name, new_name) in asset_renames {
        let old_rel = format!("assets/{old_name}");
        let new_rel = format!("assets/{new_name}");
        updated = updated.replace(&old_rel, &new_rel);
        let old_wiki = format!("![[{old_name}");
        let new_wiki = format!("![[{new_name}");
        updated = updated.replace(&old_wiki, &new_wiki);
    }
    updated
}

fn migrate_assets_dir(
    source_root: &Path,
    target_root: &Path,
) -> Result<HashMap<String, String>, CoreError> {
    let mut renames = HashMap::new();
    let source_assets = source_root.join("assets");
    if !source_assets.is_dir() {
        return Ok(renames);
    }
    let target_assets = target_root.join("assets");
    fs::create_dir_all(&target_assets)?;
    for entry in fs::read_dir(&source_assets)? {
        let Ok(entry) = entry else {
            continue;
        };
        let src_path = entry.path();
        if !src_path.is_file() {
            continue;
        }
        let Some(name_os) = src_path.file_name() else {
            continue;
        };
        let dst_path = target_assets.join(name_os);
        if !dst_path.exists() {
            fs::copy(&src_path, &dst_path)?;
            continue;
        }

        let src_bytes = fs::read(&src_path)?;
        let dst_bytes = fs::read(&dst_path)?;
        if src_bytes == dst_bytes {
            continue;
        }

        let old_name = name_os.to_string_lossy().to_string();
        let short_hash = &sha256_hex(&src_bytes)[..8];
        let stem = src_path
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| old_name.clone());
        let ext = src_path
            .extension()
            .map(|e| format!(".{}", e.to_string_lossy()))
            .unwrap_or_default();

        let mut candidate = format!("{stem}-{short_hash}{ext}");
        let mut suffix = 1u32;
        loop {
            let candidate_path = target_assets.join(&candidate);
            if !candidate_path.exists() {
                fs::write(&candidate_path, &src_bytes)?;
                renames.insert(old_name, candidate);
                break;
            }
            if fs::read(&candidate_path).ok().as_deref() == Some(src_bytes.as_slice()) {
                renames.insert(old_name, candidate);
                break;
            }
            candidate = format!("{stem}-{short_hash}-{suffix}{ext}");
            suffix += 1;
        }
    }
    Ok(renames)
}
