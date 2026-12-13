use std::fs;
use std::path::{Path, PathBuf};

use chrono::Utc;
use uuid::Uuid;

use crate::error::CoreError;
use crate::markdown::{parse_note_markdown, serialize_note_markdown};
use crate::model::{CreateNoteInput, Note, NoteColor, NoteMeta, NotePatch};

#[derive(Debug, Clone)]
pub struct NoteStore {
    notes_dir: PathBuf,
}

impl NoteStore {
    pub fn new(notes_dir: PathBuf) -> Result<Self, CoreError> {
        fs::create_dir_all(&notes_dir)?;
        Ok(Self { notes_dir })
    }

    pub fn notes_dir(&self) -> &Path {
        &self.notes_dir
    }

    fn note_path(&self, id: &str) -> Result<PathBuf, CoreError> {
        if id.is_empty()
            || id.contains('/')
            || id.contains('\\')
            || id.contains("..")
            || !id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        {
            return Err(CoreError::InvalidId(id.to_string()));
        }
        Ok(self.notes_dir.join(format!("{id}.md")))
    }

    pub fn list_notes(&self) -> Result<Vec<Note>, CoreError> {
        fs::create_dir_all(&self.notes_dir)?;
        let mut notes = Vec::new();
        for entry in fs::read_dir(&self.notes_dir)? {
            let entry = entry?;
            let path = entry.path();
            if path.extension().and_then(|s| s.to_str()) != Some("md") {
                continue;
            }
            let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            let raw = fs::read_to_string(&path)?;
            if let Ok(note) = parse_note_markdown(stem, &raw) {
                notes.push(note);
            }
        }
        notes.sort_by(|a, b| b.meta.updated_at.cmp(&a.meta.updated_at));
        Ok(notes)
    }

    pub fn get_note(&self, id: &str) -> Result<Note, CoreError> {
        let path = self.note_path(id)?;
        if !path.exists() {
            return Err(CoreError::NotFound(id.to_string()));
        }
        let raw = fs::read_to_string(&path)?;
        parse_note_markdown(id, &raw)
    }

    pub fn create_note(&self, input: Option<CreateNoteInput>) -> Result<Note, CoreError> {
        let input = input.unwrap_or_default();
        let id = Uuid::new_v4().to_string();
        let mut meta = NoteMeta::new(id);
        if let Some(color) = input.color {
            meta.color = color;
        }
        if let Some(x) = input.x {
            meta.x = x;
        }
        if let Some(y) = input.y {
            meta.y = y;
        }
        if let Some(width) = input.width {
            meta.width = width;
        }
        if let Some(height) = input.height {
            meta.height = height;
        }
        if let Some(pinned) = input.pinned {
            meta.pinned = pinned;
        }
        let note = Note {
            meta,
            content: input.content.unwrap_or_default(),
        };
        self.save_note(&note)?;
        Ok(note)
    }

    /// Atomically writes the note file (`<id>.md.tmp` -> `<id>.md`) to prevent half-written files.
    pub fn save_note(&self, note: &Note) -> Result<Note, CoreError> {
        fs::create_dir_all(&self.notes_dir)?;
        let path = self.note_path(&note.meta.id)?;
        let tmp_path = self.notes_dir.join(format!("{}.md.tmp", note.meta.id));
        let serialized = serialize_note_markdown(note)?;
        fs::write(&tmp_path, serialized)?;
        fs::rename(&tmp_path, &path)?;
        Ok(note.clone())
    }

    pub fn patch_note(&self, id: &str, patch: NotePatch) -> Result<Note, CoreError> {
        let mut note = self.get_note(id)?;
        if let Some(content) = patch.content {
            note.content = content;
        }
        if let Some(color) = patch.color {
            note.meta.color = color;
        }
        if let Some(x) = patch.x {
            note.meta.x = x;
        }
        if let Some(y) = patch.y {
            note.meta.y = y;
        }
        if let Some(width) = patch.width {
            note.meta.width = width;
        }
        if let Some(height) = patch.height {
            note.meta.height = height;
        }
        if let Some(pinned) = patch.pinned {
            note.meta.pinned = pinned;
        }
        if let Some(collapsed) = patch.collapsed {
            note.meta.collapsed = collapsed;
        }
        if let Some(visible) = patch.visible {
            note.meta.visible = visible;
        }
        note.meta.updated_at = Utc::now();
        self.save_note(&note)
    }

    pub fn delete_note(&self, id: &str) -> Result<(), CoreError> {
        let path = self.note_path(id)?;
        if !path.exists() {
            return Err(CoreError::NotFound(id.to_string()));
        }
        fs::remove_file(path)?;
        Ok(())
    }

    pub fn ensure_welcome_note(&self) -> Result<Vec<Note>, CoreError> {
        let existing = self.list_notes()?;
        if !existing.is_empty() {
            return Ok(existing);
        }
        let welcome = self.create_note(Some(CreateNoteInput {
            color: Some(NoteColor::Yellow),
            content: Some(
                "# 欢迎使用 DayNote\n\n\
                 点击任意文字即可像 **Obsidian** 一样展开原始 Markdown 语法，移开光标自动恢复渲染。\n\n\
                 - [ ] 试试点击前面的复选框勾选待办\n\
                 - [x] 本地 `.md` 文件自动实时保存\n\
                 - [ ] 点击顶部 `+` 新建多张桌面浮窗便签\n\n\
                 > 快捷键 `Ctrl+Alt+N` 可随时新建一张便签。\n"
                    .to_string(),
            ),
            ..Default::default()
        }))?;
        Ok(vec![welcome])
    }
}
