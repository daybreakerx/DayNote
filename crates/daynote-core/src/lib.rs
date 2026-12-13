pub mod error;
pub mod markdown;
pub mod model;
pub mod store;

pub use error::CoreError;
pub use markdown::{parse_note_markdown, serialize_note_markdown};
pub use model::{CreateNoteInput, Note, NoteColor, NoteMeta, NotePatch};
pub use store::NoteStore;

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn roundtrip_markdown_frontmatter_preserves_body() {
        let dir = tempdir().unwrap();
        let store = NoteStore::new(dir.path().to_path_buf()).unwrap();
        let body = "# 标题\n\n- [ ] 待办 1\n- [x] **加粗** 与 `code`\n\n保留空行与原始语法\n";
        let created = store
            .create_note(Some(CreateNoteInput {
                content: Some(body.to_string()),
                color: Some(NoteColor::Mint),
                pinned: Some(true),
                ..Default::default()
            }))
            .unwrap();

        let loaded = store.get_note(&created.meta.id).unwrap();
        assert_eq!(loaded.content, body);
        assert_eq!(loaded.meta.color, NoteColor::Mint);
        assert!(loaded.meta.pinned);
    }

    #[test]
    fn reads_plain_obsidian_markdown_without_frontmatter() {
        let raw = "# Plain Note\n\nJust markdown without frontmatter.\n";
        let note = parse_note_markdown("obsidian-note", raw).unwrap();
        assert_eq!(note.meta.id, "obsidian-note");
        assert_eq!(note.content, raw);
        assert_eq!(note.meta.color, NoteColor::Yellow);
    }

    #[test]
    fn patch_and_delete_note_lifecycle() {
        let dir = tempdir().unwrap();
        let store = NoteStore::new(dir.path().to_path_buf()).unwrap();
        let note = store.create_note(None).unwrap();

        let updated = store
            .patch_note(
                &note.meta.id,
                NotePatch {
                    content: Some("Updated body".to_string()),
                    collapsed: Some(true),
                    x: Some(300.0),
                    ..Default::default()
                },
            )
            .unwrap();

        assert_eq!(updated.content, "Updated body");
        assert!(updated.meta.collapsed);
        assert_eq!(updated.meta.x, 300.0);

        store.delete_note(&note.meta.id).unwrap();
        assert!(matches!(
            store.get_note(&note.meta.id),
            Err(CoreError::NotFound(_))
        ));
    }

    #[test]
    fn rejects_path_traversal_ids() {
        let dir = tempdir().unwrap();
        let store = NoteStore::new(dir.path().to_path_buf()).unwrap();
        assert!(matches!(
            store.get_note("../secret"),
            Err(CoreError::InvalidId(_))
        ));
    }

    #[test]
    fn creates_welcome_note_only_when_empty() {
        let dir = tempdir().unwrap();
        let store = NoteStore::new(dir.path().to_path_buf()).unwrap();
        let first = store.ensure_welcome_note().unwrap();
        assert_eq!(first.len(), 1);
        let second = store.ensure_welcome_note().unwrap();
        assert_eq!(second.len(), 1);
        assert_eq!(first[0].meta.id, second[0].meta.id);
    }
}
