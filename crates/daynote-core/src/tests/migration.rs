use std::fs;

use tempfile::tempdir;

use crate::*;

use super::{load_records, md_file_names, record_by_id, write_file};

#[test]
fn migrate_to_dir_switch_only_and_same_directory_errors() {
    let root = tempdir().unwrap();
    let source_dir = root.path().join("source");
    let target_dir = root.path().join("target");
    let source = NoteStore::new(source_dir.clone()).unwrap();
    source
        .create_note(Some(CreateNoteInput {
            title: Some("源便签".to_string()),
            content: Some("source body".to_string()),
            ..Default::default()
        }))
        .unwrap();
    write_file(&target_dir, "目标原有.md", "target body");

    let switched = source
        .migrate_to_dir(target_dir.clone(), DirectorySwitchMode::SwitchOnly)
        .unwrap();
    assert_eq!(
        fs::canonicalize(switched.notes_dir()).unwrap(),
        fs::canonicalize(&target_dir).unwrap()
    );
    let target_notes = switched.list_notes().unwrap();
    assert_eq!(target_notes.len(), 1);
    assert_eq!(target_notes[0].meta.title, "目标原有");
    assert_eq!(target_notes[0].content, "target body");
    assert!(source_dir.join("源便签.md").is_file());

    let err = source
        .migrate_to_dir(source_dir.clone(), DirectorySwitchMode::SwitchOnly)
        .unwrap_err();
    assert!(matches!(err, CoreError::Io(_)));

    let file_target = root.path().join("not-a-dir");
    fs::write(&file_target, "file").unwrap();
    assert!(source
        .migrate_to_dir(file_target, DirectorySwitchMode::SwitchOnly)
        .is_err());
}

#[test]
fn migrate_to_dir_migrate_copies_merges_suffixes_and_cleans_source() {
    let root = tempdir().unwrap();
    let source_dir = root.path().join("source");
    let target_dir = root.path().join("target");
    let source = NoteStore::new(source_dir.clone()).unwrap();
    let source_shared = source
        .create_note(Some(CreateNoteInput {
            title: Some("共享".to_string()),
            content: Some("from current".to_string()),
            color: Some(NoteColor::Mint),
            x: Some(111.0),
            pinned: Some(true),
            ..Default::default()
        }))
        .unwrap();
    let source_only = source
        .create_note(Some(CreateNoteInput {
            title: Some("仅源".to_string()),
            content: Some("only source".to_string()),
            ..Default::default()
        }))
        .unwrap();
    write_file(&source_dir, "keep.txt", "keep me");
    let source_shared_file_id = record_by_id(&source_dir, &source_shared.meta.id).file_id;

    let target = NoteStore::new(target_dir.clone()).unwrap();
    let target_shared = target
        .create_note(Some(CreateNoteInput {
            title: Some("共享".to_string()),
            content: Some("target existing".to_string()),
            color: Some(NoteColor::Lavender),
            ..Default::default()
        }))
        .unwrap();
    let target_suffix = target
        .create_note(Some(CreateNoteInput {
            title: Some("共享 (1)".to_string()),
            content: Some("target one".to_string()),
            ..Default::default()
        }))
        .unwrap();

    let migrated = source
        .migrate_to_dir(target_dir.clone(), DirectorySwitchMode::Migrate)
        .unwrap();
    assert_eq!(
        fs::canonicalize(migrated.notes_dir()).unwrap(),
        fs::canonicalize(&target_dir).unwrap()
    );
    let notes = migrated.list_notes().unwrap();
    assert_eq!(notes.len(), 4);

    let moved_shared = migrated.get_note(&source_shared.meta.id).unwrap();
    assert_eq!(moved_shared.meta.title, "共享 (2)");
    assert_eq!(moved_shared.content, "from current");
    assert_eq!(moved_shared.meta.color, NoteColor::Mint);
    assert_eq!(moved_shared.meta.x, 111.0);
    assert!(moved_shared.meta.pinned);
    assert_eq!(
        fs::read_to_string(target_dir.join("共享 (2).md")).unwrap(),
        "from current"
    );
    let moved_record = record_by_id(&target_dir, &source_shared.meta.id);
    assert_eq!(moved_record.file_name, "共享 (2).md");
    assert_eq!(
        moved_record.file_id,
        read_file_id(&target_dir.join("共享 (2).md"))
    );
    assert_ne!(moved_record.file_id, source_shared_file_id);

    let moved_only = migrated.get_note(&source_only.meta.id).unwrap();
    assert_eq!(moved_only.meta.title, "仅源");
    assert_eq!(moved_only.content, "only source");
    assert_eq!(
        fs::read_to_string(target_dir.join("仅源.md")).unwrap(),
        "only source"
    );

    let original_target = migrated.get_note(&target_shared.meta.id).unwrap();
    assert_eq!(original_target.meta.title, "共享");
    assert_eq!(original_target.content, "target existing");
    assert_eq!(original_target.meta.color, NoteColor::Lavender);
    assert_eq!(
        fs::read_to_string(target_dir.join("共享.md")).unwrap(),
        "target existing"
    );

    let original_suffix = migrated.get_note(&target_suffix.meta.id).unwrap();
    assert_eq!(original_suffix.meta.title, "共享 (1)");
    assert_eq!(original_suffix.content, "target one");
    assert_eq!(
        fs::read_to_string(target_dir.join("共享 (1).md")).unwrap(),
        "target one"
    );

    assert_eq!(load_records(&target_dir).len(), 4);
    assert!(md_file_names(&source_dir).is_empty());
    assert_eq!(
        fs::read_to_string(source_dir.join("keep.txt")).unwrap(),
        "keep me"
    );
    assert!(migrated.sync_directory().unwrap().is_empty());
}

#[test]
fn migrate_to_dir_preserves_tab_groups_and_remaps_colliding_ids() {
    let root = tempdir().unwrap();
    let source_dir = root.path().join("source");
    let target_dir = root.path().join("target");

    let source = NoteStore::new(source_dir.clone()).unwrap();
    let src_a = source
        .create_note(Some(CreateNoteInput {
            title: Some("源A".into()),
            content: Some("source A body".into()),
            ..Default::default()
        }))
        .unwrap();
    let src_b = source
        .create_note(Some(CreateNoteInput {
            title: Some("源B".into()),
            content: Some("source B body".into()),
            ..Default::default()
        }))
        .unwrap();
    let src_group = source
        .merge_into_group(
            &src_a.meta.id,
            std::slice::from_ref(&src_b.meta.id),
            Some(&src_b.meta.id),
        )
        .unwrap();
    source
        .patch_tab_group(
            &src_group.id,
            TabGroupPatch {
                x: Some(210.0),
                y: Some(310.0),
                pinned: Some(true),
                dock_edge: Some(Some(DockEdge::Top)),
                ..Default::default()
            },
        )
        .unwrap();

    // Seed target directory with a colliding note ID (same id as src_a!) and an existing target group.
    let target = NoteStore::new(target_dir.clone()).unwrap();
    let colliding = Note {
        meta: NoteMeta::new_with_title(src_a.meta.id.clone(), "目标冲突".into()),
        content: "target colliding body".into(),
    };
    target.save_note(&colliding).unwrap();
    let tgt_other = target
        .create_note(Some(CreateNoteInput {
            title: Some("目标另一张".into()),
            content: Some("target other".into()),
            ..Default::default()
        }))
        .unwrap();
    let tgt_group = target
        .merge_into_group(&colliding.meta.id, std::slice::from_ref(&tgt_other.meta.id), None)
        .unwrap();

    let migrated = source
        .migrate_to_dir(target_dir.clone(), DirectorySwitchMode::Migrate)
        .unwrap();

    let groups = migrated.list_tab_groups().unwrap();
    assert_eq!(groups.len(), 2);

    // Existing target group still intact with original colliding note id.
    let kept_tgt_group = migrated.get_tab_group(&tgt_group.id).unwrap();
    assert_eq!(
        kept_tgt_group.note_ids,
        vec![colliding.meta.id.clone(), tgt_other.meta.id.clone()]
    );

    // Migrated source group preserved with remapped src_a id and intact src_b id.
    let moved_group = groups
        .iter()
        .find(|g| g.id != tgt_group.id)
        .expect("migrated group should exist");
    assert_eq!(moved_group.note_ids.len(), 2);
    assert_eq!(moved_group.x, 210.0);
    assert_eq!(moved_group.y, 310.0);
    assert!(moved_group.pinned);
    assert_eq!(moved_group.dock_edge, Some(DockEdge::Top));
    assert_eq!(moved_group.active_note_id, src_b.meta.id);
    assert_eq!(moved_group.note_ids[1], src_b.meta.id);

    let remapped_a_id = &moved_group.note_ids[0];
    assert_ne!(remapped_a_id, &src_a.meta.id);
    let remapped_a = migrated.get_note(remapped_a_id).unwrap();
    assert_eq!(remapped_a.meta.title, "源A");
    assert_eq!(remapped_a.content, "source A body");
    assert_eq!(remapped_a.meta.dock_edge, Some(DockEdge::Top));

    let untouched_colliding = migrated.get_note(&colliding.meta.id).unwrap();
    assert_eq!(untouched_colliding.meta.title, "目标冲突");
    assert_eq!(untouched_colliding.content, "target colliding body");
    assert!(migrated.sync_directory().unwrap().is_empty());
}

#[test]
fn migrate_to_dir_renames_colliding_asset_with_different_content_by_short_hash() {
    let src_dir = tempdir().unwrap();
    let dst_dir = tempdir().unwrap();

    fs::create_dir_all(src_dir.path().join("assets")).unwrap();
    fs::write(src_dir.path().join("assets").join("photo.png"), b"source-image-bytes").unwrap();

    fs::create_dir_all(dst_dir.path().join("assets")).unwrap();
    fs::write(dst_dir.path().join("assets").join("photo.png"), b"target-existing-bytes").unwrap();

    let src_store = NoteStore::new(src_dir.path().to_path_buf()).unwrap();
    src_store
        .create_note(Some(CreateNoteInput {
            title: Some("WithImage".into()),
            content: Some("Look: ![pic](assets/photo.png) and ![[photo.png]]".into()),
            ..Default::default()
        }))
        .unwrap();

    let migrated = src_store
        .migrate_to_dir(dst_dir.path().to_path_buf(), DirectorySwitchMode::Migrate)
        .unwrap();

    // Target's existing photo.png must remain untouched.
    assert_eq!(
        fs::read(dst_dir.path().join("assets").join("photo.png")).unwrap(),
        b"target-existing-bytes"
    );

    // Migrated note should reference the renamed hash-suffixed asset, which contains source bytes.
    let notes = migrated.list_notes().unwrap();
    let note = notes.iter().find(|n| n.meta.title == "WithImage").unwrap();
    assert!(!note.content.contains("assets/photo.png"));
    assert!(note.content.contains("assets/photo-"));
    assert!(note.content.contains("![[photo-"));

    let asset_files: Vec<String> = fs::read_dir(dst_dir.path().join("assets"))
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().to_string())
        .collect();
    assert_eq!(asset_files.len(), 2);
    let renamed = asset_files
        .iter()
        .find(|n| n.starts_with("photo-") && n.ends_with(".png"))
        .expect("hash-renamed asset should exist");
    assert_eq!(
        fs::read(dst_dir.path().join("assets").join(renamed)).unwrap(),
        b"source-image-bytes"
    );
}
