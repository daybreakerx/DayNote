pub mod error;
pub mod markdown;
pub mod model;
pub mod store;

pub use error::CoreError;
pub use markdown::{parse_note_markdown, serialize_note_markdown};
pub use model::{CreateNoteInput, DockEdge, Note, NoteColor, NoteMeta, NotePatch};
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
                dock_edge: Some(DockEdge::Right),
                ..Default::default()
            }))
            .unwrap();

        let loaded = store.get_note(&created.meta.id).unwrap();
        assert_eq!(loaded.content, body);
        assert_eq!(loaded.meta.color, NoteColor::Mint);
        assert!(loaded.meta.pinned);
        assert_eq!(loaded.meta.dock_edge, Some(DockEdge::Right));
    }

    #[test]
    fn reads_plain_obsidian_markdown_without_frontmatter() {
        let raw = "# Plain Note\n\nJust markdown without frontmatter.\n";
        let note = parse_note_markdown("obsidian-note", raw).unwrap();
        assert_eq!(note.meta.id, "obsidian-note");
        assert_eq!(note.content, raw);
        assert_eq!(note.meta.color, NoteColor::Yellow);
        assert_eq!(note.meta.dock_edge, None);
    }

    #[test]
    fn parses_frontmatter_without_trailing_newline_and_empty_frontmatter() {
        let eof_fm = "---\nid: empty-body\ncolor: sky\ndockEdge: left\n---";
        let note = parse_note_markdown("fallback", eof_fm).unwrap();
        assert_eq!(note.meta.id, "empty-body");
        assert_eq!(note.meta.color, NoteColor::Sky);
        assert_eq!(note.meta.dock_edge, Some(DockEdge::Left));
        assert_eq!(note.content, "");

        let empty_fm = "---\n---\nHello world";
        let note2 = parse_note_markdown("empty-fm", empty_fm).unwrap();
        assert_eq!(note2.meta.id, "empty-fm");
        assert_eq!(note2.content, "Hello world");
    }

    #[test]
    fn set_dock_edge_and_update_geometry_lifecycle() {
        let dir = tempdir().unwrap();
        let store = NoteStore::new(dir.path().to_path_buf()).unwrap();
        let note = store.create_note(None).unwrap();
        assert_eq!(note.meta.dock_edge, None);

        let docked = store
            .set_dock_edge(&note.meta.id, Some(DockEdge::Top))
            .unwrap();
        assert_eq!(docked.meta.dock_edge, Some(DockEdge::Top));

        let moved = store
            .update_geometry(&note.meta.id, 420.0, 0.0, 350.0, None)
            .unwrap();
        assert_eq!(moved.meta.x, 420.0);
        assert_eq!(moved.meta.y, 0.0);
        assert_eq!(moved.meta.width, 350.0);
        assert_eq!(moved.meta.height, note.meta.height);

        let undocked = store.set_dock_edge(&note.meta.id, None).unwrap();
        assert_eq!(undocked.meta.dock_edge, None);

        // Serialized markdown should omit dockEdge when None
        let raw = serialize_note_markdown(&undocked).unwrap();
        assert!(!raw.contains("dockEdge"));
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

    #[test]
    fn create_note_uses_anchor_offset() {
        let dir = tempdir().unwrap();
        let store = NoteStore::new(dir.path().to_path_buf()).unwrap();
        let base = store
            .create_note(Some(CreateNoteInput {
                x: Some(200.0),
                y: Some(300.0),
                color: Some(NoteColor::Lavender),
                ..Default::default()
            }))
            .unwrap();

        let child = store
            .create_note(Some(CreateNoteInput {
                anchor_note_id: Some(base.meta.id.clone()),
                ..Default::default()
            }))
            .unwrap();
        assert_eq!(child.meta.x, 228.0);
        assert_eq!(child.meta.y, 328.0);
        assert_eq!(child.meta.color, NoteColor::Lavender);
    }
}
