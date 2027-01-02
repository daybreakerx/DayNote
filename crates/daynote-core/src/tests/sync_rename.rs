use std::fs;

use tempfile::tempdir;

use crate::*;

use super::{assert_no_tmp_files, load_records, md_file_names, record_by_id, sha256_hex, write_file};

#[test]
fn extract_legacy_frontmatter_handles_private_and_user_keys() {
    let legacy_raw = "---\n\
id: old-note\n\
x: 42\n\
y: 43\n\
width: 400\n\
height: 500\n\
color: sky\n\
pinned: true\n\
collapsed: true\n\
visible: true\n\
dockEdge: right\n\
createdAt: 2024-01-02T03:04:05Z\n\
updatedAt: 2024-01-02T03:05:00Z\n\
---\n\
# Old\n\nbody\n";
    let (legacy, cleaned) = extract_legacy_daynote_frontmatter(legacy_raw).unwrap();
    assert_eq!(legacy.id.as_deref(), Some("old-note"));
    assert_eq!(legacy.x, Some(42.0));
    assert_eq!(legacy.y, Some(43.0));
    assert_eq!(legacy.width, Some(400.0));
    assert_eq!(legacy.height, Some(500.0));
    assert_eq!(legacy.color, Some(NoteColor::Sky));
    assert_eq!(legacy.pinned, Some(true));
    assert_eq!(legacy.collapsed, Some(true));
    assert_eq!(legacy.visible, Some(true));
    assert_eq!(legacy.dock_edge, Some(DockEdge::Right));
    assert!(legacy.created_at.is_some());
    assert!(legacy.updated_at.is_some());
    assert_eq!(cleaned, "# Old\n\nbody\n");
    assert!(!cleaned.contains("---"));

    let mixed_raw = "---\n\
id: old-2\n\
color: pink\n\
tags:\n\
  - a\n\
  - b\n\
author: Alice\n\
---\n\
Body\n";
    let (legacy2, cleaned2) = extract_legacy_daynote_frontmatter(mixed_raw).unwrap();
    assert_eq!(legacy2.id.as_deref(), Some("old-2"));
    assert_eq!(legacy2.color, Some(NoteColor::Pink));
    assert!(cleaned2.starts_with("---\n"));
    assert!(cleaned2.contains("tags:"));
    assert!(cleaned2.contains("author: Alice"));
    assert!(cleaned2.ends_with("---\nBody\n"));
    assert!(!cleaned2.contains("dockEdge"));
    assert!(!cleaned2.contains("\nid:"));
    assert!(!cleaned2.contains("color:"));
    assert!(extract_legacy_daynote_frontmatter(&cleaned2).is_none());

    let ordinary = "---\ntags:\n  - daily\nauthor: Bob\n---\n# Plain\n";
    assert!(extract_legacy_daynote_frontmatter(ordinary).is_none());
    let single_private = "---\nid: user-id\ntags:\n  - x\n---\n# Plain\n";
    assert!(extract_legacy_daynote_frontmatter(single_private).is_none());
    assert!(extract_legacy_daynote_frontmatter("---\n---\nHello").is_none());
    assert!(
        extract_legacy_daynote_frontmatter("---\n: [\n---\nBody")
            .is_none()
    );
    assert!(extract_legacy_daynote_frontmatter(
        "prefix\n---\nid: x\ncolor: sky\n---\nBody"
    )
    .is_none());

    let crlf_raw = "---\r\nid: old-3\r\ncolor: mint\r\n---\r\nLine 1\r\nLine 2\r\n";
    let (legacy3, cleaned3) = extract_legacy_daynote_frontmatter(crlf_raw).unwrap();
    assert_eq!(legacy3.id.as_deref(), Some("old-3"));
    assert_eq!(legacy3.color, Some(NoteColor::Mint));
    assert_eq!(cleaned3, "Line 1\nLine 2\n");
}

#[test]
fn legacy_and_plain_files_are_migrated_on_sync() {
    let dir = tempdir().unwrap();
    let legacy_content = "---\n\
id: legacy-note-1\n\
x: 222\n\
y: 111\n\
width: 350\n\
height: 430\n\
color: lavender\n\
pinned: true\n\
collapsed: false\n\
visible: true\n\
dockEdge: left\n\
tags:\n\
  - legacy\n\
author: Alice\n\
---\n\
# 旧便签\n\n保留用户字段与正文\n";
    write_file(dir.path(), "旧便签.md", legacy_content);
    let ordinary = "---\ntags:\n  - daily\nauthor: Bob\n---\n# Obsidian\n\nuntouched\n";
    write_file(dir.path(), "Obsidian 笔记.md", ordinary);
    let single_private = "---\nid: user-id\n---\n# Single\n";
    write_file(dir.path(), "单字段.md", single_private);
    write_file(dir.path(), "plain.md", "plain body\r\nline2\r\n");

    let store = NoteStore::new(dir.path().to_path_buf()).unwrap();
    let notes = store.list_notes().unwrap();
    assert_eq!(notes.len(), 4);

    let legacy_record = record_by_id(dir.path(), "legacy-note-1");
    assert_eq!(legacy_record.meta.title, "旧便签");
    assert_eq!(legacy_record.file_name, "旧便签.md");
    assert_eq!(legacy_record.meta.x, 222.0);
    assert_eq!(legacy_record.meta.y, 111.0);
    assert_eq!(legacy_record.meta.width, 350.0);
    assert_eq!(legacy_record.meta.height, 430.0);
    assert_eq!(legacy_record.meta.color, NoteColor::Lavender);
    assert!(legacy_record.meta.pinned);
    assert_eq!(legacy_record.meta.dock_edge, Some(DockEdge::Left));

    let migrated_raw = fs::read_to_string(dir.path().join("旧便签.md")).unwrap();
    assert!(migrated_raw.starts_with("---\n"));
    assert!(migrated_raw.contains("tags:"));
    assert!(migrated_raw.contains("author: Alice"));
    assert!(migrated_raw.contains("# 旧便签"));
    assert!(!migrated_raw.contains("dockEdge"));
    assert!(!migrated_raw.contains("legacy-note-1"));
    assert!(!migrated_raw.contains("lavender"));
    assert!(extract_legacy_daynote_frontmatter(&migrated_raw).is_none());
    assert_eq!(legacy_record.content_hash, content_hash(&migrated_raw));

    let obsidian = notes
        .iter()
        .find(|note| note.meta.title == "Obsidian 笔记")
        .unwrap();
    assert_eq!(obsidian.content, ordinary);
    assert_eq!(obsidian.meta.color, NoteColor::Yellow);
    assert_eq!(obsidian.meta.dock_edge, None);
    assert_eq!(
        fs::read_to_string(dir.path().join("Obsidian 笔记.md")).unwrap(),
        ordinary
    );

    let single = notes
        .iter()
        .find(|note| note.meta.title == "单字段")
        .unwrap();
    assert_eq!(single.content, single_private);
    assert_ne!(single.meta.id, "user-id");

    let plain = notes
        .iter()
        .find(|note| note.meta.title == "plain")
        .unwrap();
    assert_eq!(plain.content, "plain body\r\nline2\r\n");
    let plain_record = record_by_id(dir.path(), &plain.meta.id);
    assert_eq!(plain_record.content_hash, content_hash("plain body\nline2\n"));
    assert_eq!(plain_record.content_hash, sha256_hex("plain body\nline2\n"));

    let report = store.sync_directory().unwrap();
    assert!(report.is_empty());
    assert_no_tmp_files(dir.path());
}

#[test]
fn sync_reports_added_and_ignores_hidden_and_nested_files() {
    let dir = tempdir().unwrap();
    let store = NoteStore::new(dir.path().to_path_buf()).unwrap();
    write_file(dir.path(), "legacy.md", "---\nid: leg-1\ncolor: sky\n---\nbody");
    write_file(dir.path(), "fresh.md", "fresh body");
    write_file(dir.path(), ".hidden.md", "hidden");
    write_file(dir.path(), "notes.txt", "not markdown");
    write_file(&dir.path().join("nested"), "nested.md", "nested");
    write_file(
        &dir.path().join(".daynote"),
        "inside.md",
        "meta dir markdown",
    );

    let report = store.sync_directory().unwrap();
    assert_eq!(report.added.len(), 2);
    assert!(report.added.contains(&"leg-1".to_string()));
    assert!(report.renamed.is_empty());
    assert!(report.removed.is_empty());
    assert!(report.content_changed.is_empty());

    let names = md_file_names(dir.path());
    assert_eq!(names, vec!["fresh.md", "legacy.md"]);
    assert_eq!(
        fs::read_to_string(dir.path().join(".hidden.md")).unwrap(),
        "hidden"
    );
    assert_eq!(
        fs::read_to_string(dir.path().join("nested").join("nested.md")).unwrap(),
        "nested"
    );
    assert_eq!(
        fs::read_to_string(dir.path().join(".daynote").join("inside.md")).unwrap(),
        "meta dir markdown"
    );
    assert_eq!(store.list_notes().unwrap().len(), 2);
}

#[test]
fn external_content_edit_reports_content_changed_and_preserves_ui() {
    let dir = tempdir().unwrap();
    let store = NoteStore::new(dir.path().to_path_buf()).unwrap();
    let note = store
        .create_note(Some(CreateNoteInput {
            title: Some("编辑".to_string()),
            content: Some("old\n".to_string()),
            color: Some(NoteColor::Pink),
            x: Some(300.0),
            pinned: Some(true),
            ..Default::default()
        }))
        .unwrap();

    fs::write(dir.path().join("编辑.md"), "new\r\ncontent\r\n").unwrap();
    let report = store.sync_directory().unwrap();
    assert_eq!(report.content_changed, vec![note.meta.id.clone()]);
    assert!(report.added.is_empty());
    assert!(report.removed.is_empty());
    assert!(report.renamed.is_empty());

    let loaded = store.get_note(&note.meta.id).unwrap();
    assert_eq!(loaded.content, "new\r\ncontent\r\n");
    assert_eq!(loaded.meta.color, NoteColor::Pink);
    assert_eq!(loaded.meta.x, 300.0);
    assert!(loaded.meta.pinned);
    let record = record_by_id(dir.path(), &note.meta.id);
    assert_eq!(record.content_hash, sha256_hex("new\ncontent\n"));

    // CRLF-only change has the same normalized hash and should not be reported.
    fs::write(dir.path().join("编辑.md"), "new\ncontent\n").unwrap();
    let report2 = store.sync_directory().unwrap();
    assert!(report2.content_changed.is_empty());
    assert!(report2.is_empty());
}

#[test]
fn external_atomic_replace_same_name_updates_file_id_and_content() {
    let dir = tempdir().unwrap();
    let store = NoteStore::new(dir.path().to_path_buf()).unwrap();
    let note = store
        .create_note(Some(CreateNoteInput {
            title: Some("替换".to_string()),
            content: Some("before".to_string()),
            color: Some(NoteColor::Sky),
            x: Some(180.0),
            ..Default::default()
        }))
        .unwrap();
    let old_record = record_by_id(dir.path(), &note.meta.id);

    let tmp = dir.path().join(".editor-save.tmp");
    fs::write(&tmp, "after atomic replace").unwrap();
    fs::rename(&tmp, dir.path().join("替换.md")).unwrap();

    let report = store.sync_directory().unwrap();
    assert_eq!(report.content_changed, vec![note.meta.id.clone()]);
    assert!(report.renamed.is_empty());
    assert!(report.added.is_empty());
    assert!(report.removed.is_empty());
    let new_record = record_by_id(dir.path(), &note.meta.id);
    assert_eq!(
        new_record.file_id,
        read_file_id(&dir.path().join("替换.md"))
    );
    assert_ne!(new_record.file_id, old_record.file_id);
    assert_eq!(new_record.content_hash, sha256_hex("after atomic replace"));
    let loaded = store.get_note(&note.meta.id).unwrap();
    assert_eq!(loaded.meta.color, NoteColor::Sky);
    assert_eq!(loaded.meta.x, 180.0);
    assert_eq!(loaded.content, "after atomic replace");
}

#[test]
fn external_delete_reports_removed() {
    let dir = tempdir().unwrap();
    let store = NoteStore::new(dir.path().to_path_buf()).unwrap();
    let note = store
        .create_note(Some(CreateNoteInput {
            title: Some("删除".to_string()),
            content: Some("bye".to_string()),
            ..Default::default()
        }))
        .unwrap();

    fs::remove_file(dir.path().join("删除.md")).unwrap();
    let report = store.sync_directory().unwrap();
    assert_eq!(report.removed, vec![note.meta.id.clone()]);
    assert!(report.added.is_empty());
    assert!(report.renamed.is_empty());
    assert!(report.content_changed.is_empty());
    assert!(matches!(
        store.get_note(&note.meta.id),
        Err(CoreError::NotFound(_))
    ));
    assert!(load_records(dir.path()).is_empty());
}

#[test]
fn external_rename_tracks_same_file_id_even_with_modified_content() {
    let dir = tempdir().unwrap();
    let store = NoteStore::new(dir.path().to_path_buf()).unwrap();
    let note = store
        .create_note(Some(CreateNoteInput {
            title: Some("旧名".to_string()),
            content: Some("v1".to_string()),
            color: Some(NoteColor::Mint),
            x: Some(321.0),
            pinned: Some(true),
            ..Default::default()
        }))
        .unwrap();

    fs::rename(
        dir.path().join("旧名.md"),
        dir.path().join("新名.md"),
    )
    .unwrap();
    fs::write(dir.path().join("新名.md"), "v2 renamed").unwrap();

    let report = store.sync_directory().unwrap();
    assert_eq!(
        report.renamed,
        vec![(note.meta.id.clone(), "新名".to_string())]
    );
    assert_eq!(report.content_changed, vec![note.meta.id.clone()]);
    assert!(report.added.is_empty());
    assert!(report.removed.is_empty());

    let loaded = store.get_note(&note.meta.id).unwrap();
    assert_eq!(loaded.meta.title, "新名");
    assert_eq!(loaded.meta.color, NoteColor::Mint);
    assert_eq!(loaded.meta.x, 321.0);
    assert!(loaded.meta.pinned);
    assert_eq!(loaded.content, "v2 renamed");
    assert!(!dir.path().join("旧名.md").exists());
    let record = record_by_id(dir.path(), &note.meta.id);
    assert_eq!(record.file_name, "新名.md");
    assert_eq!(record.content_hash, sha256_hex("v2 renamed"));
    assert_eq!(
        record.file_id,
        read_file_id(&dir.path().join("新名.md"))
    );
    assert!(store.sync_directory().unwrap().is_empty());
}

#[test]
fn external_rename_falls_back_to_unique_content_hash() {
    let dir = tempdir().unwrap();
    let store = NoteStore::new(dir.path().to_path_buf()).unwrap();
    let note = store
        .create_note(Some(CreateNoteInput {
            title: Some("云旧".to_string()),
            content: Some("unique cloud content 123".to_string()),
            color: Some(NoteColor::Lavender),
            x: Some(250.0),
            ..Default::default()
        }))
        .unwrap();
    let old_file_id = record_by_id(dir.path(), &note.meta.id).file_id;

    // Simulate a cloud sync replacing the file: a new file appears with the same content
    // while the old one is removed.
    write_file(dir.path(), "云新.md", "unique cloud content 123");
    fs::remove_file(dir.path().join("云旧.md")).unwrap();

    let report = store.sync_directory().unwrap();
    assert_eq!(
        report.renamed,
        vec![(note.meta.id.clone(), "云新".to_string())]
    );
    assert!(report.content_changed.is_empty());
    assert!(report.added.is_empty());
    assert!(report.removed.is_empty());

    let loaded = store.get_note(&note.meta.id).unwrap();
    assert_eq!(loaded.meta.title, "云新");
    assert_eq!(loaded.meta.color, NoteColor::Lavender);
    assert_eq!(loaded.meta.x, 250.0);
    let record = record_by_id(dir.path(), &note.meta.id);
    assert_eq!(record.file_name, "云新.md");
    assert_ne!(record.file_id, old_file_id);
    assert_eq!(
        record.file_id,
        read_file_id(&dir.path().join("云新.md"))
    );
}

#[test]
fn content_hash_fallback_requires_unique_non_empty_hash() {
    let dir = tempdir().unwrap();
    let store = NoteStore::new(dir.path().to_path_buf()).unwrap();
    let a = store
        .create_note(Some(CreateNoteInput {
            title: Some("重复A".to_string()),
            content: Some("duplicate content".to_string()),
            ..Default::default()
        }))
        .unwrap();
    let b = store
        .create_note(Some(CreateNoteInput {
            title: Some("重复B".to_string()),
            content: Some("duplicate content".to_string()),
            ..Default::default()
        }))
        .unwrap();
    fs::remove_file(dir.path().join("重复A.md")).unwrap();
    fs::remove_file(dir.path().join("重复B.md")).unwrap();
    write_file(dir.path(), "新重复1.md", "duplicate content");
    write_file(dir.path(), "新重复2.md", "duplicate content");

    let report = store.sync_directory().unwrap();
    assert!(report.renamed.is_empty());
    let mut removed = report.removed.clone();
    removed.sort();
    let mut expected_removed = vec![a.meta.id.clone(), b.meta.id.clone()];
    expected_removed.sort();
    assert_eq!(removed, expected_removed);
    assert_eq!(report.added.len(), 2);
    let records = load_records(dir.path());
    assert_eq!(records.len(), 2);
    assert!(records
        .iter()
        .all(|record| record.meta.id != a.meta.id && record.meta.id != b.meta.id));

    let empty_note = store
        .create_note(Some(CreateNoteInput {
            title: Some("空便签".to_string()),
            content: Some(String::new()),
            ..Default::default()
        }))
        .unwrap();
    fs::remove_file(dir.path().join("空便签.md")).unwrap();
    write_file(dir.path(), "新空便签.md", "");
    let report2 = store.sync_directory().unwrap();
    assert!(report2.renamed.is_empty());
    assert_eq!(report2.removed, vec![empty_note.meta.id.clone()]);
    assert_eq!(report2.added.len(), 1);
    assert_ne!(report2.added[0], empty_note.meta.id);
}

#[test]
fn handle_external_rename_updates_meta_immediately() {
    let dir = tempdir().unwrap();
    let store = NoteStore::new(dir.path().to_path_buf()).unwrap();
    let note = store
        .create_note(Some(CreateNoteInput {
            title: Some("旧文件".to_string()),
            content: Some("body content".to_string()),
            color: Some(NoteColor::Sky),
            ..Default::default()
        }))
        .unwrap();

    fs::rename(
        dir.path().join("旧文件.md"),
        dir.path().join("改名后.md"),
    )
    .unwrap();
    let updated = store
        .handle_external_rename("旧文件.md", "改名后.md")
        .unwrap()
        .expect("renamed note should be returned");
    assert_eq!(updated.meta.id, note.meta.id);
    assert_eq!(updated.meta.title, "改名后");
    assert_eq!(updated.meta.color, NoteColor::Sky);
    assert_eq!(updated.content, "body content");

    let record = record_by_id(dir.path(), &note.meta.id);
    assert_eq!(record.file_name, "改名后.md");
    assert_eq!(record.meta.title, "改名后");
    assert_eq!(
        record.file_id,
        read_file_id(&dir.path().join("改名后.md"))
    );
    assert!(store.sync_directory().unwrap().is_empty());

    assert_eq!(
        store
            .handle_external_rename("不存在.md", "也不存在.md")
            .unwrap(),
        None
    );

    // A late explicit event after sync already updated the record still resolves the note.
    let late = store
        .handle_external_rename("旧文件.md", "改名后.md")
        .unwrap()
        .expect("fallback lookup by new file name");
    assert_eq!(late.meta.id, note.meta.id);
    assert_eq!(late.meta.title, "改名后");

    fs::rename(
        dir.path().join("改名后.md"),
        dir.path().join("最终名.md"),
    )
    .unwrap();
    let final_note = store
        .handle_external_rename("改名后", "最终名")
        .unwrap()
        .expect("title-style event names should also resolve");
    assert_eq!(final_note.meta.id, note.meta.id);
    assert_eq!(final_note.meta.title, "最终名");
    assert_eq!(record_by_id(dir.path(), &note.meta.id).file_name, "最终名.md");
}

#[cfg(windows)]
#[test]
fn scan_disk_aborts_sync_on_windows_sharing_lock_without_dropping_meta() {
    use std::os::windows::fs::OpenOptionsExt;

    let dir = tempdir().unwrap();
    let store = NoteStore::new(dir.path().to_path_buf()).unwrap();
    let note = store
        .create_note(Some(CreateNoteInput {
            title: Some("被锁定便签".into()),
            content: Some("locked body".into()),
            ..Default::default()
        }))
        .unwrap();

    let md_path = dir.path().join("被锁定便签.md");
    // Acquire an exclusive lock (share_mode = 0) so another reader hits ERROR_SHARING_VIOLATION.
    let _exclusive = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .share_mode(0)
        .open(&md_path)
        .unwrap();

    let result = store.sync_directory();
    assert!(result.is_err(), "sync_directory must fail while file is exclusively locked");

    // Record MUST still exist in meta.json (never dropped on lock conflict).
    let records = load_records(dir.path());
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].meta.id, note.meta.id);
}

#[cfg(windows)]
#[test]
fn list_notes_strict_returns_err_on_windows_sharing_lock() {
    use std::os::windows::fs::OpenOptionsExt;

    let dir = tempdir().unwrap();
    let store = NoteStore::new(dir.path().to_path_buf()).unwrap();
    store
        .create_note(Some(CreateNoteInput {
            title: Some("locked-strict".into()),
            content: Some("body".into()),
            ..Default::default()
        }))
        .unwrap();

    let md_path = dir.path().join("locked-strict.md");
    let _exclusive = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .share_mode(0)
        .open(&md_path)
        .unwrap();

    let result = store.list_notes_strict();
    assert!(
        result.is_err(),
        "list_notes_strict must abort with Err on sharing lock instead of skipping"
    );
}
