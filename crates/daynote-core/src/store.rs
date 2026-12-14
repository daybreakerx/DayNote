use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use chrono::Utc;
use uuid::Uuid;

use crate::error::CoreError;
use crate::markdown::{parse_note_markdown, serialize_note_markdown};
use crate::model::{CreateNoteInput, DockEdge, Note, NoteColor, NoteMeta, NotePatch};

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
            let Ok(entry) = entry else {
                continue;
            };
            let path = entry.path();
            if path.extension().and_then(|s| s.to_str()) != Some("md") {
                continue;
            }
            let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            let Ok(raw) = fs::read_to_string(&path) else {
                continue;
            };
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

        if let Some(width) = input.width {
            meta.width = width;
        }
        if let Some(height) = input.height {
            meta.height = height;
        }

        if let Some(anchor_id) = input.anchor_note_id.as_deref() {
            if let Ok(anchor) = self.get_note(anchor_id) {
                match anchor.meta.dock_edge {
                    Some(DockEdge::Right) => {
                        // Offset inward from the right edge accounting for width differences.
                        let aligned_x = anchor
                            .meta
                            .x
                            .min(anchor.meta.x + anchor.meta.width - meta.width);
                        meta.x = aligned_x - 28.0;
                        meta.y = anchor.meta.y + 28.0;
                    }
                    Some(DockEdge::Left) => {
                        meta.x = anchor.meta.x + 28.0;
                        meta.y = anchor.meta.y + 28.0;
                    }
                    Some(DockEdge::Top) => {
                        meta.x = anchor.meta.x + 28.0;
                        meta.y = anchor.meta.y + 40.0;
                    }
                    None => {
                        meta.x = anchor.meta.x + 28.0;
                        meta.y = anchor.meta.y + 28.0;
                    }
                }
                if input.color.is_none() {
                    meta.color = anchor.meta.color;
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

        let note = Note {
            meta,
            content: input.content.unwrap_or_default(),
        };
        self.save_note(&note)?;
        Ok(note)
    }

    /// Atomically writes the note file (`<id>.<nonce>.md.tmp` -> `<id>.md`) to prevent half-written files.
    /// Includes brief retry on `PermissionDenied` for transient Windows file locks (antivirus / sync tools).
    pub fn save_note(&self, note: &Note) -> Result<Note, CoreError> {
        fs::create_dir_all(&self.notes_dir)?;
        let path = self.note_path(&note.meta.id)?;
        let nonce = Uuid::new_v4().simple().to_string();
        let tmp_path = self
            .notes_dir
            .join(format!(".{}.{}.md.tmp", note.meta.id, &nonce[..8]));
        let serialized = serialize_note_markdown(note)?;
        fs::write(&tmp_path, serialized)?;

        let mut last_err = None;
        for attempt in 0..3 {
            match fs::rename(&tmp_path, &path) {
                Ok(()) => {
                    last_err = None;
                    break;
                }
                Err(err) if err.kind() == ErrorKind::PermissionDenied && attempt < 2 => {
                    last_err = Some(err);
                    thread::sleep(Duration::from_millis(20));
                }
                Err(err) => {
                    last_err = Some(err);
                    break;
                }
            }
        }

        if let Some(err) = last_err {
            let _ = fs::remove_file(&tmp_path);
            return Err(CoreError::Io(err));
        }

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

    /// Updates persisted window geometry without altering note content or content timestamps.
    pub fn update_geometry(
        &self,
        id: &str,
        x: f64,
        y: f64,
        width: f64,
        height: Option<f64>,
    ) -> Result<Note, CoreError> {
        let mut note = self.get_note(id)?;
        note.meta.x = x;
        note.meta.y = y;
        note.meta.width = width;
        if let Some(h) = height {
            note.meta.height = h;
        }
        self.save_note(&note)
    }

    /// Explicitly sets or clears `dock_edge` (avoids Option<Option<T>> ambiguity in NotePatch).
    pub fn set_dock_edge(&self, id: &str, dock_edge: Option<DockEdge>) -> Result<Note, CoreError> {
        let mut note = self.get_note(id)?;
        note.meta.dock_edge = dock_edge;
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
                 - [ ] 拖到屏幕左/右/上边缘可自动贴边隐藏，鼠标靠近即滑出\n\n\
                 > 快捷键 `Ctrl+Alt+N` 可随时新建一张便签。\n"
                    .to_string(),
            ),
            ..Default::default()
        }))?;
        Ok(vec![welcome])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn create_note_from_right_docked_narrow_anchor_offsets_inward() {
        let dir = std::env::temp_dir().join(format!("daynote-test-{}", Uuid::new_v4()));
        let store = NoteStore::new(dir.clone()).unwrap();

        let anchor = store
            .create_note(Some(CreateNoteInput {
                x: Some(1680.0),
                y: Some(200.0),
                width: Some(240.0),
                dock_edge: Some(DockEdge::Right),
                ..Default::default()
            }))
            .unwrap();

        // Default new note width is 320.0; aligned_x = min(1680, 1680+240-320) = 1600 -> 1572
        let child = store
            .create_note(Some(CreateNoteInput {
                anchor_note_id: Some(anchor.meta.id.clone()),
                ..Default::default()
            }))
            .unwrap();

        assert_eq!(child.meta.x, 1572.0);
        assert_eq!(child.meta.y, 228.0);
        assert_eq!(child.meta.dock_edge, None);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn create_note_preserves_negative_monitor_coordinates() {
        let dir = std::env::temp_dir().join(format!("daynote-test-{}", Uuid::new_v4()));
        let store = NoteStore::new(dir.clone()).unwrap();

        let anchor = store
            .create_note(Some(CreateNoteInput {
                x: Some(-320.0),
                y: Some(100.0),
                width: Some(320.0),
                dock_edge: Some(DockEdge::Right),
                ..Default::default()
            }))
            .unwrap();

        let child = store
            .create_note(Some(CreateNoteInput {
                anchor_note_id: Some(anchor.meta.id.clone()),
                ..Default::default()
            }))
            .unwrap();

        assert_eq!(child.meta.x, -348.0);
        assert_eq!(child.meta.y, 128.0);

        let _ = fs::remove_dir_all(&dir);
    }
}
