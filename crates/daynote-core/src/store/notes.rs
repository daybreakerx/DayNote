use std::fs;
use std::io::ErrorKind;

use chrono::Utc;
use uuid::Uuid;

use crate::error::CoreError;
use crate::file_id::read_file_id;
use crate::markdown::content_hash;
use crate::meta_store::{atomic_write, MetaDocument, NoteRecord};
use crate::model::{CreateNoteInput, DockEdge, Note, NoteColor, NoteMeta, NotePatch};

use super::groups::normalize_groups;
use super::io::{
    find_group_index, find_record_index, format_file_name, name_conflicts, read_note_file,
    validate_note_id, validate_title,
};
use super::NoteStore;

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

impl NoteStore {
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
    pub(super) fn load_document_for_group(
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
}
