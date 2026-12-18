use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use chrono::Utc;
use uuid::Uuid;

use crate::error::CoreError;
use crate::file_id::read_file_id;
use crate::markdown::{content_hash, extract_legacy_daynote_frontmatter};
use crate::meta_store::{atomic_write, MetaStore, NoteRecord};
use crate::model::{
    CreateNoteInput, DirectorySwitchMode, DockEdge, Note, NoteColor, NoteMeta, NotePatch,
};

const WELCOME_NOTE_TITLE: &str = "欢迎使用 DayNote";
const WELCOME_NOTE_CONTENT: &str = "# 欢迎使用 DayNote\n\n\
点击任意文字即可像 **Obsidian** 一样展开原始 Markdown 语法，移开光标自动恢复渲染。\n\n\
- [ ] 点击顶部标题可直接重命名便签文件\n\
- [x] 纯净本地 `.md` 存储，不污染你的 Obsidian Frontmatter\n\
- [ ] 拖到屏幕左/右/上边缘可贴边隐藏，点锁图标可暂时保持展开\n\
- [ ] 右键系统托盘图标可打开设置、切换存储目录与自定义快捷键\n\n\
> 快捷键 `Ctrl+Alt+N` 可随时新建一张便签。\n";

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
}

impl SyncReport {
    pub fn is_empty(&self) -> bool {
        self.renamed.is_empty()
            && self.added.is_empty()
            && self.removed.is_empty()
            && self.content_changed.is_empty()
    }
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
}

impl NoteStore {
    pub fn new(notes_dir: PathBuf) -> Result<Self, CoreError> {
        fs::create_dir_all(&notes_dir)?;
        let store = Self { notes_dir };
        store.sync_directory()?;
        Ok(store)
    }

    pub fn notes_dir(&self) -> &Path {
        &self.notes_dir
    }

    fn meta_store(&self) -> MetaStore {
        MetaStore::new(&self.notes_dir)
    }

    fn load_records(&self) -> Result<Vec<NoteRecord>, CoreError> {
        let mut records = self.meta_store().load()?;
        for record in &mut records {
            normalize_record(record);
        }
        Ok(records)
    }

    fn save_records(&self, records: &[NoteRecord]) -> Result<(), CoreError> {
        self.meta_store().save(records)
    }

    fn scan_disk(&self) -> Result<Vec<DiskFile>, CoreError> {
        fs::create_dir_all(&self.notes_dir)?;
        let mut files = Vec::new();
        for entry in fs::read_dir(&self.notes_dir)? {
            let Ok(entry) = entry else {
                continue;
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
            let Ok(raw_content) = fs::read_to_string(&path) else {
                continue;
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
        Ok(files)
    }

    /// Scans top-level `*.md` files and reconciles them with `.daynote/meta.json`.
    ///
    /// Matching order:
    /// 1. exact `file_name` match (updates `file_id`/`content_hash`, keeps UI state);
    /// 2. remaining orphans vs untracked files by OS `file_id`;
    /// 3. remaining orphans vs untracked files by unique non-empty `content_hash`;
    /// 4. untracked files become legacy-migrated notes or brand-new plain notes;
    /// 5. unmatched orphan records are removed.
    pub fn sync_directory(&self) -> Result<SyncReport, CoreError> {
        fs::create_dir_all(&self.notes_dir)?;
        let meta_store = self.meta_store();
        let meta_existed = meta_store.exists();
        let mut records = meta_store.load()?;
        let mut dirty = !meta_existed;
        for record in &mut records {
            if normalize_record(record) {
                dirty = true;
            }
        }

        let disk_files = self.scan_disk()?;
        let mut report = SyncReport::default();
        let mut disk_matched = vec![false; disk_files.len()];
        let mut record_matched = vec![false; records.len()];

        // 1. Exact file_name matches.
        for (rec_idx, record) in records.iter_mut().enumerate() {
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

        if dirty {
            meta_store.save(&final_records)?;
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
        let mut records = meta_store.load()?;
        for record in &mut records {
            normalize_record(record);
        }

        let Some(pos) = records.iter().position(|record| {
            old_candidates
                .iter()
                .any(|candidate| candidate == &record.file_name)
        }) else {
            // The event may race with (or arrive after) a directory sync.
            let _ = self.sync_directory()?;
            let synced = self.load_records()?;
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
        if records
            .iter()
            .enumerate()
            .any(|(idx, record)| idx != pos && name_conflicts(&record.file_name, &new_name))
        {
            return Err(CoreError::DuplicateTitle(new_title));
        }

        let target_path = self.notes_dir.join(&new_name);
        records[pos].file_name = new_name.clone();
        records[pos].meta.title = new_title;
        if target_path.exists() {
            records[pos].file_id = read_file_id(&target_path);
        } else {
            records[pos].file_id = None;
        }
        let meta = records[pos].meta.clone();
        meta_store.save(&records)?;

        match fs::read_to_string(&target_path) {
            Ok(content) => Ok(Some(Note { meta, content })),
            Err(err) if err.kind() == ErrorKind::NotFound => Ok(None),
            Err(err) => Err(CoreError::Io(err)),
        }
    }

    pub fn list_notes(&self) -> Result<Vec<Note>, CoreError> {
        self.sync_directory()?;
        let records = self.load_records()?;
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

    pub fn get_note(&self, id: &str) -> Result<Note, CoreError> {
        validate_note_id(id)?;
        self.sync_directory()?;
        let records = self.load_records()?;
        let pos = find_record_index(&records, id)?;
        let record = &records[pos];
        let content = read_note_file(&self.notes_dir.join(&record.file_name), id)?;
        Ok(Note {
            meta: record.meta.clone(),
            content,
        })
    }

    pub fn create_note(&self, input: Option<CreateNoteInput>) -> Result<Note, CoreError> {
        let input = input.unwrap_or_default();
        self.sync_directory()?;
        let mut records = self.load_records()?;

        let title = match input.title.as_deref() {
            Some(title) => {
                validate_title(title)?;
                let file_name = format_file_name(title);
                let duplicate = records.iter().any(|r| {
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
            None => self.next_auto_title(&records),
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
            if let Some(anchor) = records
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
        records.push(NoteRecord {
            meta,
            file_name,
            file_id,
            content_hash: hash,
        });
        self.save_records(&records)?;
        Ok(note)
    }

    fn next_auto_title(&self, records: &[NoteRecord]) -> String {
        let mut index = 1u64;
        loop {
            let candidate = format!("新便签 {index}");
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
        let mut records = self.load_records()?;
        let title = if note.meta.title.is_empty() {
            note.meta.id.clone()
        } else {
            note.meta.title.clone()
        };
        validate_title(&title)?;
        let file_name = format_file_name(&title);

        if let Some(pos) = records.iter().position(|r| r.meta.id == note.meta.id) {
            let old_file_name = records[pos].file_name.clone();
            if records.iter().enumerate().any(|(idx, record)| {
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
            records[pos] = NoteRecord {
                meta: new_meta.clone(),
                file_name,
                file_id: new_file_id,
                content_hash: content_hash(&note.content),
            };
            self.save_records(&records)?;
            Ok(Note {
                meta: new_meta,
                content: note.content.clone(),
            })
        } else {
            if records.iter().any(|record| {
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
            records.push(NoteRecord {
                meta: new_meta.clone(),
                file_name,
                file_id: new_file_id,
                content_hash: content_hash(&note.content),
            });
            self.save_records(&records)?;
            Ok(Note {
                meta: new_meta,
                content: note.content.clone(),
            })
        }
    }

    /// Updates content and/or UI metadata. UI-only changes touch `.daynote/meta.json`
    /// only; the Markdown file is rewritten solely when `patch.content` actually changes.
    pub fn patch_note(&self, id: &str, patch: NotePatch) -> Result<Note, CoreError> {
        validate_note_id(id)?;
        self.sync_directory()?;
        let mut records = self.load_records()?;
        let pos = find_record_index(&records, id)?;
        let file_name = records[pos].file_name.clone();
        let path = self.notes_dir.join(&file_name);
        let mut content = read_note_file(&path, id)?;
        let old_content = content.clone();
        if let Some(new_content) = patch.content {
            content = new_content;
        }
        let content_changed = content != old_content;

        {
            let meta = &mut records[pos].meta;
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
            records[pos].content_hash = content_hash(&content);
            records[pos].file_id = read_file_id(&path);
        }
        let result_meta = records[pos].meta.clone();
        self.save_records(&records)?;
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
        let mut records = self.load_records()?;
        let pos = find_record_index(&records, id)?;
        let old_title = records[pos].meta.title.clone();
        let old_file_name = records[pos].file_name.clone();
        if new_title == old_title {
            let content = read_note_file(&self.notes_dir.join(&old_file_name), id)?;
            return Ok(Note {
                meta: records[pos].meta.clone(),
                content,
            });
        }

        let new_file_name = format_file_name(new_title);
        if records.iter().enumerate().any(|(idx, record)| {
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
        records[pos].file_name = new_file_name;
        records[pos].meta.title = new_title.to_string();
        records[pos].meta.updated_at = Utc::now();
        records[pos].file_id = read_file_id(&new_path);
        let meta = records[pos].meta.clone();
        self.save_records(&records)?;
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
        self.sync_directory()?;
        let mut records = self.load_records()?;
        let pos = find_record_index(&records, id)?;
        records[pos].meta.x = x;
        records[pos].meta.y = y;
        records[pos].meta.width = width;
        if let Some(height) = height {
            records[pos].meta.height = height;
        }
        let meta = records[pos].meta.clone();
        let file_name = records[pos].file_name.clone();
        self.save_records(&records)?;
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
        self.sync_directory()?;
        let mut records = self.load_records()?;
        let pos = find_record_index(&records, id)?;
        records[pos].meta.dock_edge = dock_edge;
        let meta = records[pos].meta.clone();
        let file_name = records[pos].file_name.clone();
        self.save_records(&records)?;
        let content = read_note_file(&self.notes_dir.join(&file_name), id)?;
        Ok(Note { meta, content })
    }

    pub fn delete_note(&self, id: &str) -> Result<(), CoreError> {
        validate_note_id(id)?;
        self.sync_directory()?;
        let mut records = self.load_records()?;
        let pos = find_record_index(&records, id)?;
        let file_name = records[pos].file_name.clone();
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
        records.remove(pos);
        self.save_records(&records)?;
        Ok(())
    }

    pub fn ensure_welcome_note(&self) -> Result<Vec<Note>, CoreError> {
        let existing = self.list_notes()?;
        if !existing.is_empty() {
            return Ok(existing);
        }
        let welcome = self.create_note(Some(CreateNoteInput {
            title: Some(WELCOME_NOTE_TITLE.to_string()),
            color: Some(NoteColor::Yellow),
            content: Some(WELCOME_NOTE_CONTENT.to_string()),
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
                let source_records = self.load_records()?;
                let target_store = NoteStore::new(target_dir.clone())?;
                let mut target_records = target_store.load_records()?;
                let mut used_file_names: Vec<String> = target_records
                    .iter()
                    .map(|record| record.file_name.clone())
                    .collect();
                let mut used_ids: HashSet<String> = target_records
                    .iter()
                    .map(|record| record.meta.id.clone())
                    .collect();
                let mut migrated_sources: Vec<PathBuf> = Vec::new();
                let mut migrated_records: Vec<NoteRecord> = Vec::new();

                for source in &source_records {
                    let source_path = self.notes_dir.join(&source.file_name);
                    if !source_path.is_file() {
                        continue;
                    }
                    let bytes = fs::read(&source_path)?;
                    let content_text = String::from_utf8(bytes.clone()).map_err(|err| {
                        CoreError::Io(std::io::Error::new(ErrorKind::InvalidData, err))
                    })?;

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
                    if used_ids.contains(&meta.id) {
                        meta.id = generate_unique_id(&mut used_ids);
                    } else {
                        used_ids.insert(meta.id.clone());
                    }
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

                target_records.extend(migrated_records);
                target_store.save_records(&target_records)?;

                for source_path in migrated_sources {
                    if source_path.exists() {
                        match fs::remove_file(&source_path) {
                            Ok(()) => {}
                            Err(err) if err.kind() == ErrorKind::NotFound => {}
                            Err(err) => return Err(CoreError::Io(err)),
                        }
                    }
                }
                migrate_assets_dir(&self.notes_dir, target_store.notes_dir())?;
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
        let records = self.load_records()?;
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

    pub fn save_image_asset(
        &self,
        mime_type: &str,
        bytes: &[u8],
    ) -> Result<(String, String), CoreError> {
        const MAX_IMAGE_BYTES: usize = 20 * 1024 * 1024;
        if bytes.is_empty() {
            return Err(CoreError::Io(std::io::Error::new(
                ErrorKind::InvalidInput,
                "剪贴板图片内容为空",
            )));
        }
        if bytes.len() > MAX_IMAGE_BYTES {
            return Err(CoreError::Io(std::io::Error::new(
                ErrorKind::InvalidInput,
                "图片体积不能超过 20 MB",
            )));
        }
        let ext = extension_for_image_mime(mime_type).ok_or_else(|| {
            CoreError::Io(std::io::Error::new(
                ErrorKind::InvalidInput,
                format!("不支持的图片格式：{mime_type}"),
            ))
        })?;
        let assets_dir = self.notes_dir.join("assets");
        fs::create_dir_all(&assets_dir)?;

        let stamp = Utc::now().format("%Y%m%d-%H%M%S");
        let suffix = &Uuid::new_v4().simple().to_string()[..6];
        let file_name = format!("pasted-{stamp}-{suffix}.{ext}");
        let target_path = assets_dir.join(&file_name);
        atomic_write(&target_path, bytes)?;

        Ok((format!("assets/{file_name}"), file_name))
    }

    pub fn read_image_asset(&self, rel_path: &str) -> Result<(String, Vec<u8>), CoreError> {
        const MAX_IMAGE_BYTES: u64 = 20 * 1024 * 1024;
        let sanitized = sanitize_relative_asset_path(rel_path).ok_or_else(|| {
            CoreError::Io(std::io::Error::new(
                ErrorKind::InvalidInput,
                "无效的图片路径",
            ))
        })?;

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
            return Err(CoreError::Io(std::io::Error::new(
                ErrorKind::PermissionDenied,
                "图片路径超出当前数据目录范围",
            )));
        }

        let ext = canonical_target
            .extension()
            .and_then(|s| s.to_str())
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default();
        let mime = mime_for_image_extension(&ext).ok_or_else(|| {
            CoreError::Io(std::io::Error::new(
                ErrorKind::InvalidInput,
                "不支持的图片文件类型",
            ))
        })?;

        let meta = fs::metadata(&canonical_target)?;
        if meta.len() > MAX_IMAGE_BYTES {
            return Err(CoreError::Io(std::io::Error::new(
                ErrorKind::InvalidInput,
                "图片体积过大",
            )));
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

/// Validates a note title against DayNote's cross-platform file-naming rules.
pub fn validate_title(title: &str) -> Result<(), CoreError> {
    let invalid = title.is_empty()
        || title == "."
        || title == ".."
        || title.starts_with('.')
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

fn generate_unique_id(used: &mut HashSet<String>) -> String {
    loop {
        let id = Uuid::new_v4().to_string();
        if used.insert(id.clone()) {
            return id;
        }
    }
}

fn read_note_file(path: &Path, id: &str) -> Result<String, CoreError> {
    match fs::read_to_string(path) {
        Ok(content) => Ok(content),
        Err(err) if err.kind() == ErrorKind::NotFound => {
            Err(CoreError::NotFound(id.to_string()))
        }
        Err(err) => Err(CoreError::Io(err)),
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

fn migrate_assets_dir(source_root: &Path, target_root: &Path) -> Result<(), CoreError> {
    let source_assets = source_root.join("assets");
    if !source_assets.is_dir() {
        return Ok(());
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
        let Some(name) = src_path.file_name() else {
            continue;
        };
        let dst_path = target_assets.join(name);
        if !dst_path.exists() {
            fs::copy(&src_path, &dst_path)?;
        }
    }
    Ok(())
}
