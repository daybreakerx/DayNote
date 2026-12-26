use std::fs;
use std::path::Path;
use std::thread;
use std::time::Duration;

use sha2::{Digest, Sha256};
use tempfile::tempdir;

use crate::*;

fn sha256_hex(content: &str) -> String {
    let normalized = content.replace("\r\n", "\n");
    let digest = Sha256::digest(normalized.as_bytes());
    digest
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>()
}

fn load_records(dir: &Path) -> Vec<NoteRecord> {
    MetaStore::new(dir).load().unwrap()
}

fn record_by_id(dir: &Path, id: &str) -> NoteRecord {
    load_records(dir)
        .into_iter()
        .find(|record| record.meta.id == id)
        .expect("record not found")
}

fn write_file(dir: &Path, name: &str, content: &str) {
    fs::create_dir_all(dir).unwrap();
    fs::write(dir.join(name), content).unwrap();
}

fn md_file_names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.file_name().to_string_lossy().to_string())
        .filter(|name| name.ends_with(".md") && !name.starts_with('.'))
        .collect();
    names.sort();
    names
}

fn assert_no_tmp_files(dir: &Path) {
    for path in [dir.to_path_buf(), dir.join(".daynote")] {
        if !path.is_dir() {
            continue;
        }
        for entry in fs::read_dir(&path).unwrap() {
            let name = entry.unwrap().file_name().to_string_lossy().to_string();
            assert!(!name.ends_with(".tmp"), "leftover temp file: {name}");
        }
    }
}

#[test]
fn create_note_writes_pure_markdown_and_external_meta() {
    let dir = tempdir().unwrap();
    let store = NoteStore::new(dir.path().to_path_buf()).unwrap();
    let body = "# 标题\n\n- [ ] 待办 1\n- [x] **加粗** 与 `code`\n\n保留空行与原始语法\n";
    let note = store
        .create_note(Some(CreateNoteInput {
            title: Some("我的便签 1".to_string()),
            content: Some(body.to_string()),
            color: Some(NoteColor::Mint),
            pinned: Some(true),
            dock_edge: Some(DockEdge::Right),
            x: Some(222.0),
            y: Some(333.0),
            ..Default::default()
        }))
        .unwrap();

    assert_eq!(note.meta.title, "我的便签 1");
    assert_eq!(note.meta.color, NoteColor::Mint);
    assert!(note.meta.pinned);
    assert_eq!(note.meta.dock_edge, Some(DockEdge::Right));

    let md_path = dir.path().join("我的便签 1.md");
    assert_eq!(fs::read_to_string(&md_path).unwrap(), body);
    for private_key in ["dockEdge", "createdAt", "updatedAt", "pinned", "color"] {
        assert!(!body.contains(private_key));
    }

    let meta_path = dir.path().join(".daynote").join("meta.json");
    assert!(meta_path.is_file());
    let meta_raw = fs::read_to_string(&meta_path).unwrap();
    assert!(meta_raw.contains("我的便签 1"));

    let record = record_by_id(dir.path(), &note.meta.id);
    assert_eq!(record.file_name, "我的便签 1.md");
    assert_eq!(record.content_hash, sha256_hex(body));
    assert_eq!(record.content_hash, content_hash(body));
    let file_id = record.file_id.expect("file id should be present");
    assert!(file_id.starts_with("win:") || file_id.starts_with("unix:"));
    assert_no_tmp_files(dir.path());

    let loaded = store.get_note(&note.meta.id).unwrap();
    assert_eq!(loaded.content, body);
    assert_eq!(loaded.meta, note.meta);
}

#[test]
fn auto_titles_use_smallest_free_number() {
    let dir = tempdir().unwrap();
    let store = NoteStore::new(dir.path().to_path_buf()).unwrap();

    let first = store.create_note(None).unwrap();
    assert_eq!(first.meta.title, "新便签 1");
    assert!(dir.path().join("新便签 1.md").is_file());

    let second = store.create_note(None).unwrap();
    assert_eq!(second.meta.title, "新便签 2");
    assert!(dir.path().join("新便签 2.md").is_file());

    store.delete_note(&first.meta.id).unwrap();
    let third = store.create_note(None).unwrap();
    assert_eq!(third.meta.title, "新便签 1");
    assert!(dir.path().join("新便签 1.md").is_file());

    write_file(dir.path(), "新便签 3.md", "external");
    store.sync_directory().unwrap();
    let fourth = store.create_note(None).unwrap();
    assert_eq!(fourth.meta.title, "新便签 4");
}

#[test]
fn explicit_title_validation_accepts_and_rejects() {
    let valid = [
        "中文标题",
        "Hello World 123",
        "笔记 - 副本 (1)",
        "a.b_c!",
        "含标点，。、！？",
        "emoji 😀 标题",
    ];
    for title in valid {
        validate_title(title).unwrap_or_else(|err| panic!("expected valid {title}: {err}"));
    }
    validate_title(&"a".repeat(120)).unwrap();

    let mut invalid: Vec<String> = vec![
        String::new(),
        ".".into(),
        "..".into(),
        ".hidden".into(),
        "foo.".into(),
        "foo ".into(),
        "a/b".into(),
        "a\\b".into(),
        "a:b".into(),
        "a*b".into(),
        "a?b".into(),
        "a\"b".into(),
        "a<b".into(),
        "a>b".into(),
        "a|b".into(),
        "a\nb".into(),
        "a\tb".into(),
        "a\u{0001}b".into(),
        "CON".into(),
        "con".into(),
        "PRN".into(),
        "AUX".into(),
        "NUL".into(),
        "COM1".into(),
        "com9".into(),
        "LPT1".into(),
        "lpt9".into(),
        "CON.txt".into(),
    ];
    invalid.push("a".repeat(121));

    for title in invalid {
        match validate_title(&title) {
            Err(CoreError::InvalidTitle(arg)) => {
                assert_eq!(arg, title);
                assert_eq!(
                    CoreError::InvalidTitle(arg).to_string(),
                    format!("便签名称无效：{title}")
                );
            }
            other => panic!("expected invalid title {title:?}, got {other:?}"),
        }
    }

    let dir = tempdir().unwrap();
    let store = NoteStore::new(dir.path().to_path_buf()).unwrap();
    let err = store
        .create_note(Some(CreateNoteInput {
            title: Some("bad:name".to_string()),
            ..Default::default()
        }))
        .unwrap_err();
    assert!(matches!(err, CoreError::InvalidTitle(_)));
    assert!(md_file_names(dir.path()).is_empty());
}

#[test]
fn duplicate_title_is_rejected() {
    let dir = tempdir().unwrap();
    let store = NoteStore::new(dir.path().to_path_buf()).unwrap();
    store
        .create_note(Some(CreateNoteInput {
            title: Some("重复便签".to_string()),
            ..Default::default()
        }))
        .unwrap();
    let err = store
        .create_note(Some(CreateNoteInput {
            title: Some("重复便签".to_string()),
            ..Default::default()
        }))
        .unwrap_err();
    assert!(matches!(&err, CoreError::DuplicateTitle(title) if title == "重复便签"));
    assert_eq!(err.to_string(), "已存在同名便签：重复便签");

    #[cfg(windows)]
    {
        store
            .create_note(Some(CreateNoteInput {
                title: Some("abc".to_string()),
                ..Default::default()
            }))
            .unwrap();
        let err = store
            .create_note(Some(CreateNoteInput {
                title: Some("ABC".to_string()),
                ..Default::default()
            }))
            .unwrap_err();
        assert!(matches!(err, CoreError::DuplicateTitle(_)));
    }

    let reloaded = NoteStore::new(dir.path().to_path_buf()).unwrap();
    let duplicate = reloaded
        .create_note(Some(CreateNoteInput {
            title: Some("重复便签".to_string()),
            ..Default::default()
        }))
        .unwrap_err();
    assert!(matches!(duplicate, CoreError::DuplicateTitle(_)));
}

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

#[test]
fn rename_note_validates_duplicates_and_updates_metadata() {
    let dir = tempdir().unwrap();
    let store = NoteStore::new(dir.path().to_path_buf()).unwrap();
    let first = store
        .create_note(Some(CreateNoteInput {
            title: Some("占位".to_string()),
            content: Some("first body".to_string()),
            color: Some(NoteColor::Mint),
            ..Default::default()
        }))
        .unwrap();
    let second = store
        .create_note(Some(CreateNoteInput {
            title: Some("目标占用".to_string()),
            content: Some("second body".to_string()),
            ..Default::default()
        }))
        .unwrap();

    let unchanged = store.rename_note(&first.meta.id, "占位").unwrap();
    assert_eq!(unchanged.meta.title, "占位");
    assert_eq!(unchanged.content, "first body");

    let invalid = store.rename_note(&first.meta.id, "bad/name").unwrap_err();
    assert!(matches!(invalid, CoreError::InvalidTitle(_)));
    assert!(dir.path().join("占位.md").is_file());

    let duplicate = store
        .rename_note(&first.meta.id, "目标占用")
        .unwrap_err();
    assert!(
        matches!(&duplicate, CoreError::DuplicateTitle(title) if title == "目标占用")
    );
    assert_eq!(duplicate.to_string(), "已存在同名便签：目标占用");
    assert!(dir.path().join("占位.md").is_file());
    assert!(dir.path().join("目标占用.md").is_file());

    let old_updated_at = first.meta.updated_at;
    let renamed = store.rename_note(&first.meta.id, "新标题").unwrap();
    assert_eq!(renamed.meta.id, first.meta.id);
    assert_eq!(renamed.meta.title, "新标题");
    assert_eq!(renamed.meta.color, NoteColor::Mint);
    assert_eq!(renamed.content, "first body");
    assert!(renamed.meta.updated_at >= old_updated_at);
    assert!(!dir.path().join("占位.md").exists());
    assert_eq!(
        fs::read_to_string(dir.path().join("新标题.md")).unwrap(),
        "first body"
    );
    let record = record_by_id(dir.path(), &first.meta.id);
    assert_eq!(record.file_name, "新标题.md");
    assert_eq!(record.meta.title, "新标题");
    assert_eq!(
        record.file_id,
        read_file_id(&dir.path().join("新标题.md"))
    );
    assert!(store.sync_directory().unwrap().is_empty());

    let renamed_conflict = store.rename_note(&second.meta.id, "新标题").unwrap_err();
    assert!(matches!(renamed_conflict, CoreError::DuplicateTitle(_)));
    assert_eq!(record_by_id(dir.path(), &second.meta.id).meta.title, "目标占用");
}

#[test]
fn rename_note_allows_case_only_change() {
    let dir = tempdir().unwrap();
    let store = NoteStore::new(dir.path().to_path_buf()).unwrap();
    let note = store
        .create_note(Some(CreateNoteInput {
            title: Some("abc".to_string()),
            content: Some("case body".to_string()),
            ..Default::default()
        }))
        .unwrap();

    let renamed = store.rename_note(&note.meta.id, "ABC").unwrap();
    assert_eq!(renamed.meta.title, "ABC");
    assert_eq!(renamed.content, "case body");
    let record = record_by_id(dir.path(), &note.meta.id);
    assert_eq!(record.file_name, "ABC.md");
    let names = md_file_names(dir.path());
    assert_eq!(names, vec!["ABC.md"]);
    assert!(store.sync_directory().unwrap().is_empty());

    #[cfg(windows)]
    {
        let other = store
            .create_note(Some(CreateNoteInput {
                title: Some("WORLD".to_string()),
                ..Default::default()
            }))
            .unwrap();
        let err = store.rename_note(&note.meta.id, "world").unwrap_err();
        assert!(matches!(err, CoreError::DuplicateTitle(_)));
        assert_eq!(record_by_id(dir.path(), &other.meta.id).meta.title, "WORLD");
    }
}

#[test]
fn ui_metadata_updates_only_touch_meta_json() {
    let dir = tempdir().unwrap();
    let store = NoteStore::new(dir.path().to_path_buf()).unwrap();
    let note = store
        .create_note(Some(CreateNoteInput {
            title: Some("元数据".to_string()),
            content: Some("固定正文\n".to_string()),
            ..Default::default()
        }))
        .unwrap();
    let md_path = dir.path().join("元数据.md");
    let meta_path = dir.path().join(".daynote").join("meta.json");
    let record_before = record_by_id(dir.path(), &note.meta.id);
    let before_bytes = fs::read(&md_path).unwrap();
    let before_modified = fs::metadata(&md_path).unwrap().modified().unwrap();
    let before_meta = fs::read_to_string(&meta_path).unwrap();

    thread::sleep(Duration::from_millis(30));
    let patched = store
        .patch_note(
            &note.meta.id,
            NotePatch {
                color: Some(NoteColor::Pink),
                x: Some(11.0),
                y: Some(22.0),
                width: Some(333.0),
                height: Some(444.0),
                pinned: Some(true),
                starred: None,
                mcp_visible: None,
                collapsed: Some(true),
                visible: Some(false),
                content: None,
                folded_headings: None,
            },
        )
        .unwrap();
    assert_eq!(patched.meta.color, NoteColor::Pink);
    assert_eq!(patched.meta.x, 11.0);
    assert_eq!(patched.meta.y, 22.0);
    assert_eq!(patched.meta.width, 333.0);
    assert_eq!(patched.meta.height, 444.0);
    assert!(patched.meta.pinned);
    assert!(patched.meta.collapsed);
    assert!(!patched.meta.visible);
    assert_eq!(fs::read(&md_path).unwrap(), before_bytes);
    assert_eq!(
        fs::metadata(&md_path).unwrap().modified().unwrap(),
        before_modified
    );
    let record_after = record_by_id(dir.path(), &note.meta.id);
    assert_eq!(record_after.file_id, record_before.file_id);
    assert_eq!(record_after.content_hash, record_before.content_hash);
    assert_ne!(fs::read_to_string(&meta_path).unwrap(), before_meta);

    thread::sleep(Duration::from_millis(30));
    let same_content = store
        .patch_note(
            &note.meta.id,
            NotePatch {
                content: Some("固定正文\n".to_string()),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(same_content.content, "固定正文\n");
    assert_eq!(
        fs::metadata(&md_path).unwrap().modified().unwrap(),
        before_modified
    );
    assert_eq!(fs::read(&md_path).unwrap(), before_bytes);

    thread::sleep(Duration::from_millis(30));
    let moved = store
        .set_geometry(&note.meta.id, 420.0, 0.0, 350.0, Some(500.0))
        .unwrap();
    assert_eq!(moved.meta.x, 420.0);
    assert_eq!(moved.meta.y, 0.0);
    assert_eq!(moved.meta.width, 350.0);
    assert_eq!(moved.meta.height, 500.0);
    assert_eq!(
        fs::metadata(&md_path).unwrap().modified().unwrap(),
        before_modified
    );

    let alias_moved = store
        .update_geometry(&note.meta.id, 120.0, 130.0, 320.0, None)
        .unwrap();
    assert_eq!(alias_moved.meta.x, 120.0);
    assert_eq!(alias_moved.meta.y, 130.0);
    assert_eq!(alias_moved.meta.height, 500.0);
    assert_eq!(
        fs::metadata(&md_path).unwrap().modified().unwrap(),
        before_modified
    );

    let docked = store
        .set_dock_edge(&note.meta.id, Some(DockEdge::Top))
        .unwrap();
    assert_eq!(docked.meta.dock_edge, Some(DockEdge::Top));
    let undocked = store.set_dock_edge(&note.meta.id, None).unwrap();
    assert_eq!(undocked.meta.dock_edge, None);
    assert_eq!(fs::read(&md_path).unwrap(), before_bytes);
    assert_eq!(
        fs::metadata(&md_path).unwrap().modified().unwrap(),
        before_modified
    );
    assert_no_tmp_files(dir.path());
}

#[test]
fn patch_content_change_writes_pure_markdown_and_updates_hash_and_id() {
    let dir = tempdir().unwrap();
    let store = NoteStore::new(dir.path().to_path_buf()).unwrap();
    let note = store
        .create_note(Some(CreateNoteInput {
            title: Some("内容".to_string()),
            content: Some("old content".to_string()),
            ..Default::default()
        }))
        .unwrap();
    let old_record = record_by_id(dir.path(), &note.meta.id);
    let md_path = dir.path().join("内容.md");

    let updated = store
        .patch_note(
            &note.meta.id,
            NotePatch {
                content: Some("new content\r\nsecond line".to_string()),
                collapsed: Some(true),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(updated.content, "new content\r\nsecond line");
    assert!(updated.meta.collapsed);
    assert_eq!(
        fs::read_to_string(&md_path).unwrap(),
        "new content\r\nsecond line"
    );
    let record = record_by_id(dir.path(), &note.meta.id);
    assert_eq!(
        record.content_hash,
        sha256_hex("new content\nsecond line")
    );
    assert_eq!(record.file_id, read_file_id(&md_path));
    assert_ne!(record.file_id, old_record.file_id);
    assert!(!fs::read_to_string(&md_path).unwrap().starts_with("---"));
}

#[test]
fn delete_note_removes_file_and_meta_record() {
    let dir = tempdir().unwrap();
    let store = NoteStore::new(dir.path().to_path_buf()).unwrap();
    let note = store
        .create_note(Some(CreateNoteInput {
            title: Some("待删除".to_string()),
            content: Some("bye".to_string()),
            ..Default::default()
        }))
        .unwrap();
    let md_path = dir.path().join("待删除.md");
    assert!(md_path.is_file());

    store.delete_note(&note.meta.id).unwrap();
    assert!(!md_path.exists());
    assert!(matches!(
        store.get_note(&note.meta.id),
        Err(CoreError::NotFound(_))
    ));
    assert!(load_records(dir.path()).is_empty());
    assert!(store.sync_directory().unwrap().is_empty());
}

#[test]
fn ensure_welcome_note_is_created_only_when_empty() {
    let dir = tempdir().unwrap();
    let store = NoteStore::new(dir.path().to_path_buf()).unwrap();
    let first = store.ensure_welcome_note().unwrap();
    assert_eq!(first.len(), 1);
    let welcome = &first[0];
    assert_eq!(welcome.meta.title, "欢迎使用 DayNote");
    assert_eq!(welcome.meta.color, NoteColor::Yellow);
    let expected = "# 欢迎使用 DayNote\n\n\
点击任意文字即可像 **Obsidian** 一样展开原始 Markdown 语法，移开光标自动恢复渲染。\n\n\
- [ ] 点击顶部标题可直接重命名便签文件\n\
- [x] 纯净本地 `.md` 存储，不污染你的 Obsidian Frontmatter\n\
- [ ] 拖到屏幕左/右/上边缘可贴边隐藏，点锁图标可暂时保持展开\n\
- [ ] 右键系统托盘图标可打开设置、切换存储目录与自定义快捷键\n\n\
> 快捷键 `Ctrl+Alt+N` 可随时新建一张便签。\n";
    assert_eq!(welcome.content, expected);
    assert_eq!(
        fs::read_to_string(dir.path().join("欢迎使用 DayNote.md")).unwrap(),
        expected
    );

    let second = store.ensure_welcome_note().unwrap();
    assert_eq!(second.len(), 1);
    assert_eq!(second[0].meta.id, welcome.meta.id);
    assert_eq!(md_file_names(dir.path()), vec!["欢迎使用 DayNote.md"]);

    let dir2 = tempdir().unwrap();
    write_file(dir2.path(), "已有.md", "existing");
    let store2 = NoteStore::new(dir2.path().to_path_buf()).unwrap();
    let notes = store2.ensure_welcome_note().unwrap();
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].meta.title, "已有");
    assert!(!dir2.path().join("欢迎使用 DayNote.md").exists());
}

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
fn rejects_path_traversal_ids() {
    let dir = tempdir().unwrap();
    let store = NoteStore::new(dir.path().to_path_buf()).unwrap();
    assert!(matches!(
        store.get_note("../secret"),
        Err(CoreError::InvalidId(_))
    ));
    assert!(matches!(
        store.patch_note("../secret", NotePatch::default()),
        Err(CoreError::InvalidId(_))
    ));
    assert!(matches!(
        store.rename_note("../secret", "ok"),
        Err(CoreError::InvalidId(_))
    ));
    assert!(matches!(
        store.delete_note("../secret"),
        Err(CoreError::InvalidId(_))
    ));
    assert!(matches!(
        store.set_dock_edge("../secret", None),
        Err(CoreError::InvalidId(_))
    ));
}

#[test]
fn create_note_uses_anchor_offset_and_dock_alignment() {
    let dir = tempdir().unwrap();
    let store = NoteStore::new(dir.path().to_path_buf()).unwrap();
    let base = store
        .create_note(Some(CreateNoteInput {
            title: Some("锚点".to_string()),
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
    assert_eq!(child.meta.dock_edge, None);

    let anchor = store
        .create_note(Some(CreateNoteInput {
            title: Some("右侧锚点".to_string()),
            x: Some(1680.0),
            y: Some(200.0),
            width: Some(240.0),
            dock_edge: Some(DockEdge::Right),
            ..Default::default()
        }))
        .unwrap();
    let right_child = store
        .create_note(Some(CreateNoteInput {
            anchor_note_id: Some(anchor.meta.id.clone()),
            ..Default::default()
        }))
        .unwrap();
    assert_eq!(right_child.meta.x, 1572.0);
    assert_eq!(right_child.meta.y, 228.0);
    assert_eq!(right_child.meta.dock_edge, None);

    let negative_anchor = store
        .create_note(Some(CreateNoteInput {
            title: Some("负坐标锚点".to_string()),
            x: Some(-320.0),
            y: Some(100.0),
            width: Some(320.0),
            dock_edge: Some(DockEdge::Right),
            ..Default::default()
        }))
        .unwrap();
    let negative_child = store
        .create_note(Some(CreateNoteInput {
            anchor_note_id: Some(negative_anchor.meta.id.clone()),
            ..Default::default()
        }))
        .unwrap();
    assert_eq!(negative_child.meta.x, -348.0);
    assert_eq!(negative_child.meta.y, 128.0);

    let top_anchor = store
        .create_note(Some(CreateNoteInput {
            title: Some("顶部锚点".to_string()),
            x: Some(500.0),
            y: Some(0.0),
            dock_edge: Some(DockEdge::Top),
            ..Default::default()
        }))
        .unwrap();
    let top_child = store
        .create_note(Some(CreateNoteInput {
            anchor_note_id: Some(top_anchor.meta.id.clone()),
            ..Default::default()
        }))
        .unwrap();
    assert_eq!(top_child.meta.x, 528.0);
    assert_eq!(top_child.meta.y, 40.0);

    let left_anchor = store
        .create_note(Some(CreateNoteInput {
            title: Some("左侧锚点".to_string()),
            x: Some(0.0),
            y: Some(100.0),
            dock_edge: Some(DockEdge::Left),
            ..Default::default()
        }))
        .unwrap();
    let left_child = store
        .create_note(Some(CreateNoteInput {
            anchor_note_id: Some(left_anchor.meta.id.clone()),
            ..Default::default()
        }))
        .unwrap();
    assert_eq!(left_child.meta.x, 28.0);
    assert_eq!(left_child.meta.y, 128.0);
}

#[test]
fn parse_and_serialize_markdown_compatibility() {
    let plain = "# Plain Note\n\nJust markdown without frontmatter.\n";
    let note = parse_note_markdown("obsidian-note", plain).unwrap();
    assert_eq!(note.meta.id, "obsidian-note");
    assert_eq!(note.meta.title, "obsidian-note");
    assert_eq!(note.content, plain);
    assert_eq!(note.meta.color, NoteColor::Yellow);
    assert_eq!(note.meta.dock_edge, None);
    assert_eq!(serialize_note_markdown(&note).unwrap(), plain);

    let eof_fm = "---\nid: empty-body\ncolor: sky\ndockEdge: left\n---";
    let legacy_note = parse_note_markdown("fallback", eof_fm).unwrap();
    assert_eq!(legacy_note.meta.id, "empty-body");
    assert_eq!(legacy_note.meta.title, "fallback");
    assert_eq!(legacy_note.meta.color, NoteColor::Sky);
    assert_eq!(legacy_note.meta.dock_edge, Some(DockEdge::Left));
    assert_eq!(legacy_note.content, "");
    assert_eq!(serialize_note_markdown(&legacy_note).unwrap(), "");

    let ordinary = "---\ntags:\n  - daily\n---\nHello";
    let untouched = parse_note_markdown("user-note", ordinary).unwrap();
    assert_eq!(untouched.content, ordinary);
    assert_eq!(untouched.meta.dock_edge, None);
}

#[test]
fn content_hash_normalizes_crlf() {
    assert_eq!(content_hash("a\r\nb"), content_hash("a\nb"));
    assert_eq!(content_hash("a\r\nb"), sha256_hex("a\nb"));
    assert_eq!(content_hash(""), sha256_hex(""));
    assert_eq!(
        content_hash(""),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    assert_eq!(
        normalize_markdown_content("x\r\ny\r\n"),
        "x\ny\n"
    );
}

#[test]
fn note_meta_constructors_and_directory_switch_mode_serde() {
    let legacy_ctor = NoteMeta::new("id-1".to_string());
    assert_eq!(legacy_ctor.id, "id-1");
    assert_eq!(legacy_ctor.title, "id-1");
    let titled = NoteMeta::new_with_title("id-2".to_string(), "标题".to_string());
    assert_eq!(titled.id, "id-2");
    assert_eq!(titled.title, "标题");

    let mode_json = serde_json::to_string(&DirectorySwitchMode::SwitchOnly).unwrap();
    assert_eq!(mode_json, "\"switchOnly\"");
    let mode: DirectorySwitchMode = serde_json::from_str("\"migrate\"").unwrap();
    assert_eq!(mode, DirectorySwitchMode::Migrate);
    let meta_json = serde_json::to_value(&titled).unwrap();
    assert_eq!(meta_json["title"], "标题");
}

#[test]
fn meta_json_supports_snake_case_aliases_on_load() {
    let dir = tempdir().unwrap();
    let store = NoteStore::new(dir.path().to_path_buf()).unwrap();
    let note = store
        .create_note(Some(CreateNoteInput {
            title: Some("别名".to_string()),
            content: Some("alias body".to_string()),
            ..Default::default()
        }))
        .unwrap();
    let record = record_by_id(dir.path(), &note.meta.id);
    let raw = serde_json::json!({
        "version": 1,
        "notes": [{
            "meta": record.meta,
            "file_name": record.file_name,
            "file_id": record.file_id,
            "content_hash": record.content_hash
        }]
    });
    fs::write(
        dir.path().join(".daynote").join("meta.json"),
        serde_json::to_string_pretty(&raw).unwrap(),
    )
    .unwrap();
    let loaded = store.get_note(&note.meta.id).unwrap();
    assert_eq!(loaded.meta.title, "别名");
    assert_eq!(loaded.content, "alias body");
}

#[test]
fn corrupt_meta_json_recovers_from_markdown_files() {
    let dir = tempdir().unwrap();
    let store = NoteStore::new(dir.path().to_path_buf()).unwrap();
    let note = store
        .create_note(Some(CreateNoteInput {
            title: Some("恢复".to_string()),
            content: Some("recover me".to_string()),
            color: Some(NoteColor::Pink),
            ..Default::default()
        }))
        .unwrap();
    fs::write(dir.path().join(".daynote").join("meta.json"), "{ broken json").unwrap();

    let report = store.sync_directory().unwrap();
    assert_eq!(report.added.len(), 1);
    let corrupt_backup = dir.path().join(".daynote").join("meta.json.corrupt");
    assert!(corrupt_backup.is_file());
    assert_eq!(fs::read_to_string(&corrupt_backup).unwrap(), "{ broken json");
    let records = load_records(dir.path());
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].meta.title, "恢复");
    assert_eq!(records[0].content_hash, sha256_hex("recover me"));
    assert_ne!(records[0].meta.id, note.meta.id);
    assert_eq!(
        fs::read_to_string(dir.path().join("恢复.md")).unwrap(),
        "recover me"
    );
}

#[test]
fn find_note_by_title_and_image_assets_roundtrip() {
    let dir = tempdir().unwrap();
    let store = NoteStore::new(dir.path().to_path_buf()).unwrap();
    let created = store
        .create_note(Some(CreateNoteInput {
            title: Some("项目计划".to_string()),
            content: Some("Hello".to_string()),
            ..Default::default()
        }))
        .unwrap();

    let found = store.find_note_by_title("项目计划").unwrap().unwrap();
    assert_eq!(found.meta.id, created.meta.id);
    assert!(store.find_note_by_title("不存在的便签").unwrap().is_none());

    let fake_png = vec![0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A];
    let (rel_path, file_name) = store.save_image_asset("image/png", &fake_png).unwrap();
    assert!(rel_path.starts_with("assets/img-"));
    assert!(rel_path.ends_with(".png"));
    assert!(dir.path().join("assets").join(&file_name).is_file());

    // Read by relative path
    let (mime, bytes) = store.read_image_asset(&rel_path).unwrap();
    assert_eq!(mime, "image/png");
    assert_eq!(bytes, fake_png);

    // Read by bare filename (Obsidian ![[filename.png]] fallback to assets/)
    let (mime2, bytes2) = store.read_image_asset(&file_name).unwrap();
    assert_eq!(mime2, "image/png");
    assert_eq!(bytes2, fake_png);

    // Reject path traversal
    assert!(store.read_image_asset("../secret.png").is_err());
    assert!(store.read_image_asset("assets/../../secret.png").is_err());

    // Migrate copies assets directory as well
    let target_dir = tempdir().unwrap();
    let migrated = store
        .migrate_to_dir(target_dir.path().to_path_buf(), DirectorySwitchMode::Migrate)
        .unwrap();
    assert!(migrated.notes_dir().join("assets").join(&file_name).is_file());
}

#[test]
fn folded_headings_persist_in_meta_without_mutating_markdown_file() {
    let dir = tempfile::tempdir().expect("temp dir");
    let store = NoteStore::new(dir.path().to_path_buf()).expect("store");
    let created = store
        .create_note(Some(CreateNoteInput {
            title: Some("FoldTest".to_string()),
            content: Some("# Section A\nline 1\n## Section B\nline 2\n".to_string()),
            ..Default::default()
        }))
        .expect("create");
    assert!(created.meta.folded_headings.is_empty());

    let raw_before = fs::read_to_string(dir.path().join("FoldTest.md")).expect("read md");
    let patched = store
        .patch_note(
            &created.meta.id,
            NotePatch {
                folded_headings: Some(vec!["1:Section A#0".to_string(), "2:Section B#0".to_string()]),
                ..Default::default()
            },
        )
        .expect("patch folded headings");
    assert_eq!(
        patched.meta.folded_headings,
        vec!["1:Section A#0".to_string(), "2:Section B#0".to_string()]
    );

    let raw_after = fs::read_to_string(dir.path().join("FoldTest.md")).expect("read md after");
    assert_eq!(raw_before, raw_after);

    let reloaded = store.get_note(&created.meta.id).expect("reload");
    assert_eq!(reloaded.meta.folded_headings, patched.meta.folded_headings);
}

#[test]
fn tab_group_merge_standalone_and_additional_notes() {
    let dir = tempdir().unwrap();
    let store = NoteStore::new(dir.path().to_path_buf()).unwrap();
    let a = store
        .create_note(Some(CreateNoteInput {
            title: Some("标签A".to_string()),
            content: Some("content A".to_string()),
            x: Some(150.0),
            y: Some(250.0),
            width: Some(360.0),
            height: Some(420.0),
            pinned: Some(true),
            dock_edge: Some(DockEdge::Left),
            ..Default::default()
        }))
        .unwrap();
    let b = store
        .create_note(Some(CreateNoteInput {
            title: Some("标签B".to_string()),
            content: Some("content B".to_string()),
            ..Default::default()
        }))
        .unwrap();
    let c = store
        .create_note(Some(CreateNoteInput {
            title: Some("标签C".to_string()),
            content: Some("content C".to_string()),
            ..Default::default()
        }))
        .unwrap();
    let d = store
        .create_note(Some(CreateNoteInput {
            title: Some("标签D".to_string()),
            content: Some("content D".to_string()),
            ..Default::default()
        }))
        .unwrap();

    // Cannot create a 1-note group.
    assert!(store
        .merge_into_group(&a.meta.id, std::slice::from_ref(&a.meta.id), None)
        .is_err());

    // Merge two standalone notes A + B; group inherits A's geometry/state.
    let g1 = store
        .merge_into_group(&a.meta.id, std::slice::from_ref(&b.meta.id), None)
        .unwrap();
    assert_eq!(g1.note_ids, vec![a.meta.id.clone(), b.meta.id.clone()]);
    assert_eq!(g1.active_note_id, a.meta.id);
    assert_eq!(g1.x, 150.0);
    assert_eq!(g1.y, 250.0);
    assert_eq!(g1.width, 360.0);
    assert_eq!(g1.height, 420.0);
    assert!(g1.pinned);
    assert_eq!(g1.dock_edge, Some(DockEdge::Left));
    assert!(g1.visible);

    // Member B synced its dock_edge/visible to the group.
    let b_after = store.get_note(&b.meta.id).unwrap();
    assert_eq!(b_after.meta.dock_edge, Some(DockEdge::Left));
    assert!(b_after.meta.visible);

    // Merge 3rd note C by group id.
    let g2 = store
        .merge_into_group(&g1.id, std::slice::from_ref(&c.meta.id), None)
        .unwrap();
    assert_eq!(g2.id, g1.id);
    assert_eq!(
        g2.note_ids,
        vec![a.meta.id.clone(), b.meta.id.clone(), c.meta.id.clone()]
    );
    assert_eq!(g2.active_note_id, a.meta.id);

    // Merge 4th note D by passing member note B's id and activating D: keeps natural append order.
    let g3 = store
        .merge_into_group(&b.meta.id, std::slice::from_ref(&d.meta.id), Some(&d.meta.id))
        .unwrap();
    assert_eq!(g3.id, g1.id);
    assert_eq!(g3.active_note_id, d.meta.id);
    assert_eq!(
        g3.note_ids,
        vec![
            a.meta.id.clone(),
            b.meta.id.clone(),
            c.meta.id.clone(),
            d.meta.id.clone(),
        ]
    );

    // With explicit visible_slots = Some(2), activating overflow D promotes it into the visible slots.
    let g3b = store
        .merge_into_group_with_slots(&g1.id, &[], Some(&d.meta.id), Some(2))
        .unwrap();
    assert_eq!(g3b.id, g1.id);
    assert_eq!(g3b.active_note_id, d.meta.id);
    assert_eq!(
        g3b.note_ids,
        vec![
            a.meta.id.clone(),
            d.meta.id.clone(),
            b.meta.id.clone(),
            c.meta.id.clone(),
        ]
    );

    // Reload from disk and verify persistence & query helpers.
    let reloaded = NoteStore::new(dir.path().to_path_buf()).unwrap();
    let groups = reloaded.list_tab_groups().unwrap();
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].id, g1.id);
    assert_eq!(reloaded.get_tab_group(&g1.id).unwrap(), g3b);
    assert_eq!(
        reloaded.find_group_for_note(&c.meta.id).unwrap(),
        Some(g3b.clone())
    );

    // Markdown files remain pure and untouched.
    assert_eq!(fs::read_to_string(dir.path().join("标签A.md")).unwrap(), "content A");
    assert_eq!(fs::read_to_string(dir.path().join("标签D.md")).unwrap(), "content D");

    // Merging a member out of a 2-tab group into another standalone note dissolves the old group.
    let e = store
        .create_note(Some(CreateNoteInput {
            title: Some("标签E".to_string()),
            ..Default::default()
        }))
        .unwrap();
    let f = store
        .create_note(Some(CreateNoteInput {
            title: Some("标签F".to_string()),
            ..Default::default()
        }))
        .unwrap();
    let second_group = store
        .merge_into_group(&e.meta.id, std::slice::from_ref(&f.meta.id), None)
        .unwrap();
    store
        .patch_tab_group(
            &second_group.id,
            TabGroupPatch {
                x: Some(777.0),
                y: Some(888.0),
                pinned: Some(true),
                dock_edge: Some(Some(DockEdge::Top)),
                ..Default::default()
            },
        )
        .unwrap();
    // Move F into g1 -> second_group drops to [E] and dissolves into standalone E inheriting 777/888/Top/pinned!
    store
        .merge_into_group(&g1.id, std::slice::from_ref(&f.meta.id), None)
        .unwrap();
    assert!(store.find_group_for_note(&e.meta.id).unwrap().is_none());
    let e_standalone = store.get_note(&e.meta.id).unwrap();
    assert_eq!(e_standalone.meta.x, 777.0);
    assert_eq!(e_standalone.meta.y, 888.0);
    assert!(e_standalone.meta.pinned);
    assert_eq!(e_standalone.meta.dock_edge, Some(DockEdge::Top));
}

#[test]
fn tab_group_activate_promotes_overflow_and_reorder_validates() {
    let dir = tempdir().unwrap();
    let store = NoteStore::new(dir.path().to_path_buf()).unwrap();
    let a = store.create_note(Some(CreateNoteInput { title: Some("A".into()), ..Default::default() })).unwrap();
    let b = store.create_note(Some(CreateNoteInput { title: Some("B".into()), ..Default::default() })).unwrap();
    let c = store.create_note(Some(CreateNoteInput { title: Some("C".into()), ..Default::default() })).unwrap();
    let d = store.create_note(Some(CreateNoteInput { title: Some("D".into()), ..Default::default() })).unwrap();

    let group = store
        .merge_into_group(
            &a.meta.id,
            &[b.meta.id.clone(), c.meta.id.clone(), d.meta.id.clone()],
            None,
        )
        .unwrap();
    assert_eq!(
        group.note_ids,
        vec![a.meta.id.clone(), b.meta.id.clone(), c.meta.id.clone(), d.meta.id.clone()]
    );
    assert_eq!(group.active_note_id, a.meta.id);

    // Activating index 1 (B) with 2 visible slots keeps order unchanged.
    let after_b = store
        .activate_group_tab_with_slots(&group.id, &b.meta.id, Some(2))
        .unwrap();
    assert_eq!(
        after_b.note_ids,
        vec![a.meta.id.clone(), b.meta.id.clone(), c.meta.id.clone(), d.meta.id.clone()]
    );
    assert_eq!(after_b.active_note_id, b.meta.id);

    // Activating overflow C (index 2) with 2 slots while active B is at slot 1 puts C at slot 0, keeps B at slot 1.
    let after_c = store
        .activate_group_tab_with_slots(&group.id, &c.meta.id, Some(2))
        .unwrap();
    assert_eq!(
        after_c.note_ids,
        vec![c.meta.id.clone(), b.meta.id.clone(), a.meta.id.clone(), d.meta.id.clone()]
    );
    assert_eq!(after_c.active_note_id, c.meta.id);

    // Activating overflow D (index 3) with 2 slots while active C is at slot 0 puts D at slot 1, keeps C at slot 0.
    let after_d = store
        .activate_group_tab_with_slots(&group.id, &d.meta.id, Some(2))
        .unwrap();
    assert_eq!(
        after_d.note_ids,
        vec![c.meta.id.clone(), d.meta.id.clone(), b.meta.id.clone(), a.meta.id.clone()]
    );
    assert_eq!(after_d.active_note_id, d.meta.id);

    // Default activation without visible slots only updates active_note_id and never reorders.
    let after_none = store.activate_group_tab(&group.id, &b.meta.id).unwrap();
    assert_eq!(
        after_none.note_ids,
        vec![c.meta.id.clone(), d.meta.id.clone(), b.meta.id.clone(), a.meta.id.clone()]
    );
    assert_eq!(after_none.active_note_id, b.meta.id);

    // Activating index 2/3 with 4 visible slots leaves order untouched.
    let after_slots4 = store
        .activate_group_tab_with_slots(&group.id, &a.meta.id, Some(4))
        .unwrap();
    assert_eq!(
        after_slots4.note_ids,
        vec![c.meta.id.clone(), d.meta.id.clone(), b.meta.id.clone(), a.meta.id.clone()]
    );
    assert_eq!(after_slots4.active_note_id, a.meta.id);

    // Re-activate B (slot 2, still inside 3 slots) then activate overflow A (index 3) with 3 slots:
    // A promotes to slot 1 and the previously active B stays visible at slot 2.
    store
        .activate_group_tab_with_slots(&group.id, &b.meta.id, Some(3))
        .unwrap();
    let after_slots3 = store
        .activate_group_tab_with_slots(&group.id, &a.meta.id, Some(3))
        .unwrap();
    assert_eq!(
        after_slots3.note_ids,
        vec![c.meta.id.clone(), a.meta.id.clone(), b.meta.id.clone(), d.meta.id.clone()]
    );
    assert_eq!(after_slots3.active_note_id, a.meta.id);

    // Reorder: rejects missing/duplicate/unknown ids.
    assert!(store
        .reorder_group_tabs(&group.id, &[c.meta.id.clone(), d.meta.id.clone()])
        .is_err());
    assert!(store
        .reorder_group_tabs(
            &group.id,
            &[c.meta.id.clone(), c.meta.id.clone(), b.meta.id.clone(), a.meta.id.clone()]
        )
        .is_err());

    // Valid reorder keeping active A in top 2.
    let reordered1 = store
        .reorder_group_tabs(
            &group.id,
            &[a.meta.id.clone(), c.meta.id.clone(), b.meta.id.clone(), d.meta.id.clone()],
        )
        .unwrap();
    assert_eq!(
        reordered1.note_ids,
        vec![a.meta.id.clone(), c.meta.id.clone(), b.meta.id.clone(), d.meta.id.clone()]
    );
    assert_eq!(reordered1.active_note_id, a.meta.id);

    // Valid reorder moving active A to index 3 keeps user-explicit order and preserves active_note_id.
    let reordered2 = store
        .reorder_group_tabs(
            &group.id,
            &[c.meta.id.clone(), b.meta.id.clone(), d.meta.id.clone(), a.meta.id.clone()],
        )
        .unwrap();
    assert_eq!(
        reordered2.note_ids,
        vec![c.meta.id.clone(), b.meta.id.clone(), d.meta.id.clone(), a.meta.id.clone()]
    );
    assert_eq!(reordered2.active_note_id, a.meta.id);
}

#[test]
fn tab_group_detach_from_three_and_dissolve_from_two() {
    let dir = tempdir().unwrap();
    let store = NoteStore::new(dir.path().to_path_buf()).unwrap();
    let a = store
        .create_note(Some(CreateNoteInput {
            title: Some("NoteA".into()),
            content: Some("body A".into()),
            ..Default::default()
        }))
        .unwrap();
    let b = store
        .create_note(Some(CreateNoteInput {
            title: Some("NoteB".into()),
            content: Some("body B".into()),
            ..Default::default()
        }))
        .unwrap();
    let c = store
        .create_note(Some(CreateNoteInput {
            title: Some("NoteC".into()),
            content: Some("body C".into()),
            ..Default::default()
        }))
        .unwrap();

    let group = store
        .merge_into_group(&a.meta.id, &[b.meta.id.clone(), c.meta.id.clone()], None)
        .unwrap();
    store
        .patch_tab_group(
            &group.id,
            TabGroupPatch {
                x: Some(300.0),
                y: Some(400.0),
                width: Some(450.0),
                height: Some(520.0),
                pinned: Some(true),
                collapsed: Some(true),
                visible: Some(true),
                dock_edge: Some(Some(DockEdge::Right)),
                active_note_id: None,
            },
        )
        .unwrap();

    // Detach B from 3-tab group with default offset (+24, +24).
    let out1 = store
        .detach_note_from_group(&group.id, &b.meta.id, None, None, true)
        .unwrap();
    assert_eq!(out1.detached_note.meta.id, b.meta.id);
    assert_eq!(out1.detached_note.content, "body B");
    assert_eq!(out1.detached_note.meta.x, 324.0);
    assert_eq!(out1.detached_note.meta.y, 424.0);
    assert!(out1.detached_note.meta.visible);
    assert_eq!(out1.detached_note.meta.dock_edge, None);
    assert!(!out1.detached_note.meta.collapsed);
    assert!(out1.dissolved_note.is_none());
    let rem = out1.remaining_group.expect("group should remain with 2 tabs");
    assert_eq!(rem.note_ids, vec![a.meta.id.clone(), c.meta.id.clone()]);
    assert_eq!(rem.active_note_id, a.meta.id);

    // Detach active note A from 2-tab group -> auto-dissolves into standalone note C inheriting group state.
    let out2 = store
        .detach_note_from_group(&group.id, &a.meta.id, Some(610.0), Some(720.0), false)
        .unwrap();
    assert_eq!(out2.detached_note.meta.id, a.meta.id);
    assert_eq!(out2.detached_note.content, "body A");
    assert_eq!(out2.detached_note.meta.x, 610.0);
    assert_eq!(out2.detached_note.meta.y, 720.0);
    assert!(!out2.detached_note.meta.visible);
    assert_eq!(out2.detached_note.meta.dock_edge, None);
    assert!(!out2.detached_note.meta.collapsed);
    assert!(out2.remaining_group.is_none());

    let dissolved = out2.dissolved_note.expect("C should be dissolved standalone note");
    assert_eq!(dissolved.meta.id, c.meta.id);
    assert_eq!(dissolved.content, "body C");
    assert_eq!(dissolved.meta.x, 300.0);
    assert_eq!(dissolved.meta.y, 400.0);
    assert_eq!(dissolved.meta.width, 450.0);
    assert_eq!(dissolved.meta.height, 520.0);
    assert!(dissolved.meta.pinned);
    assert!(dissolved.meta.collapsed);
    assert!(dissolved.meta.visible);
    assert_eq!(dissolved.meta.dock_edge, Some(DockEdge::Right));

    assert!(store.list_tab_groups().unwrap().is_empty());
    assert!(store.find_group_for_note(&c.meta.id).unwrap().is_none());
}

#[test]
fn note_writes_preserve_tab_groups_and_group_patches_mirror_members() {
    let dir = tempdir().unwrap();
    let store = NoteStore::new(dir.path().to_path_buf()).unwrap();
    let a = store
        .create_note(Some(CreateNoteInput {
            title: Some("组内A".into()),
            content: Some("old A".into()),
            ..Default::default()
        }))
        .unwrap();
    let b = store
        .create_note(Some(CreateNoteInput {
            title: Some("组内B".into()),
            content: Some("old B".into()),
            ..Default::default()
        }))
        .unwrap();

    let group = store
        .merge_into_group(&a.meta.id, std::slice::from_ref(&b.meta.id), None)
        .unwrap();

    // Patch note content & UI metadata.
    store
        .patch_note(
            &a.meta.id,
            NotePatch {
                content: Some("updated A".into()),
                color: Some(NoteColor::Sky),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(store.list_tab_groups().unwrap().len(), 1);

    // Rename note in-app.
    store.rename_note(&a.meta.id, "组内A改名").unwrap();
    assert_eq!(store.list_tab_groups().unwrap().len(), 1);

    // set_geometry / set_dock_edge / create_note / handle_external_rename.
    store
        .set_geometry(&b.meta.id, 10.0, 20.0, 300.0, Some(350.0))
        .unwrap();
    store.set_dock_edge(&b.meta.id, None).unwrap();
    let _c = store.create_note(None).unwrap();
    fs::rename(dir.path().join("组内B.md"), dir.path().join("组内B外改.md")).unwrap();
    store
        .handle_external_rename("组内B.md", "组内B外改.md")
        .unwrap();

    let groups = store.list_tab_groups().unwrap();
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].id, group.id);
    assert_eq!(groups[0].note_ids, vec![a.meta.id.clone(), b.meta.id.clone()]);

    // Group geometry & dock_edge helpers + JSON null clearing dockEdge.
    let moved = store
        .set_tab_group_geometry(&group.id, 50.0, 60.0, 410.0, 510.0)
        .unwrap();
    assert_eq!((moved.x, moved.y, moved.width, moved.height), (50.0, 60.0, 410.0, 510.0));

    let docked = store
        .set_tab_group_dock_edge(&group.id, Some(DockEdge::Left))
        .unwrap();
    assert_eq!(docked.dock_edge, Some(DockEdge::Left));
    assert_eq!(store.get_note(&a.meta.id).unwrap().meta.dock_edge, Some(DockEdge::Left));
    assert_eq!(store.get_note(&b.meta.id).unwrap().meta.dock_edge, Some(DockEdge::Left));

    let clear_patch: TabGroupPatch =
        serde_json::from_str(r#"{"visible": false, "dockEdge": null}"#).unwrap();
    let cleared = store.patch_tab_group(&group.id, clear_patch).unwrap();
    assert!(!cleared.visible);
    assert_eq!(cleared.dock_edge, None);
    let a_note = store.get_note(&a.meta.id).unwrap();
    let b_note = store.get_note(&b.meta.id).unwrap();
    assert!(!a_note.meta.visible);
    assert!(!b_note.meta.visible);
    assert_eq!(a_note.meta.dock_edge, None);
    assert_eq!(b_note.meta.dock_edge, None);
}

#[test]
fn deleting_or_externally_removing_note_normalizes_and_dissolves_group() {
    let dir = tempdir().unwrap();
    let store = NoteStore::new(dir.path().to_path_buf()).unwrap();
    let a = store.create_note(Some(CreateNoteInput { title: Some("DelA".into()), ..Default::default() })).unwrap();
    let b = store.create_note(Some(CreateNoteInput { title: Some("DelB".into()), ..Default::default() })).unwrap();
    let c = store.create_note(Some(CreateNoteInput { title: Some("DelC".into()), ..Default::default() })).unwrap();

    let group = store
        .merge_into_group(&a.meta.id, &[b.meta.id.clone(), c.meta.id.clone()], Some(&b.meta.id))
        .unwrap();
    store
        .patch_tab_group(
            &group.id,
            TabGroupPatch {
                x: Some(420.0),
                y: Some(180.0),
                width: Some(390.0),
                height: Some(460.0),
                pinned: Some(true),
                collapsed: Some(true),
                visible: Some(true),
                dock_edge: Some(Some(DockEdge::Right)),
                active_note_id: None,
            },
        )
        .unwrap();

    // Deleting active note B shrinks group to [A, C] and falls back active_note_id to A.
    store.delete_note(&b.meta.id).unwrap();
    let after_del = store.get_tab_group(&group.id).unwrap();
    assert_eq!(after_del.note_ids, vec![a.meta.id.clone(), c.meta.id.clone()]);
    assert_eq!(after_del.active_note_id, a.meta.id);

    // Externally removing DelC.md + sync_directory dissolves group into standalone A inheriting group state.
    fs::remove_file(dir.path().join("DelC.md")).unwrap();
    let report = store.sync_directory().unwrap();
    assert_eq!(report.removed, vec![c.meta.id.clone()]);
    assert!(store.list_tab_groups().unwrap().is_empty());

    let a_after = store.get_note(&a.meta.id).unwrap();
    assert_eq!(a_after.meta.x, 420.0);
    assert_eq!(a_after.meta.y, 180.0);
    assert_eq!(a_after.meta.width, 390.0);
    assert_eq!(a_after.meta.height, 460.0);
    assert!(a_after.meta.pinned);
    assert!(a_after.meta.collapsed);
    assert!(a_after.meta.visible);
    assert_eq!(a_after.meta.dock_edge, Some(DockEdge::Right));

    // Legacy meta.json (bare JSON array or missing groups key) loads cleanly via load_document.
    let existing_records = load_records(dir.path());
    fs::write(
        dir.path().join(".daynote").join("meta.json"),
        serde_json::to_string_pretty(&existing_records).unwrap(),
    )
    .unwrap();
    let doc = MetaStore::new(dir.path()).load_document().unwrap();
    assert_eq!(doc.notes.len(), 1);
    assert!(doc.groups.is_empty());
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
fn note_meta_starred_and_mcp_visible_defaults_and_patching() {
    let dir = tempdir().unwrap();
    let store = NoteStore::new(dir.path().to_path_buf()).unwrap();
    let created = store
        .create_note(Some(CreateNoteInput {
            title: Some("云同步字段测试".into()),
            content: Some("hello".into()),
            ..Default::default()
        }))
        .unwrap();
    assert!(!created.meta.starred);
    assert!(created.meta.mcp_visible);

    let patched = store
        .patch_note(
            &created.meta.id,
            NotePatch {
                starred: Some(true),
                mcp_visible: Some(false),
                ..Default::default()
            },
        )
        .unwrap();
    assert!(patched.meta.starred);
    assert!(!patched.meta.mcp_visible);

    let reloaded = store.get_note(&created.meta.id).unwrap();
    assert!(reloaded.meta.starred);
    assert!(!reloaded.meta.mcp_visible);

    // Backwards compatibility: missing fields in legacy meta.json deserialize to defaults.
    let legacy_json = r#"{
        "id": "legacy-1",
        "title": "旧记录",
        "createdAt": "2026-01-01T00:00:00Z",
        "updatedAt": "2026-01-01T00:00:00Z"
    }"#;
    let parsed: NoteMeta = serde_json::from_str(legacy_json).unwrap();
    assert!(!parsed.starred);
    assert!(parsed.mcp_visible);
}

#[test]
fn content_hash_normalizes_utf8_bom_and_crlf() {
    let plain = "第一行\n第二行\n";
    let with_bom_crlf = "\u{feff}第一行\r\n第二行\r\n";
    assert_eq!(normalize_markdown_content(with_bom_crlf), plain);
    assert_eq!(content_hash(with_bom_crlf), content_hash(plain));
}

#[test]
fn validate_title_matches_cloud_rules() {
    assert!(validate_title("正常便签 2026").is_ok());
    assert!(validate_title("").is_err());
    assert!(validate_title("   ").is_err());
    assert!(validate_title(" leading").is_err());
    assert!(validate_title("trailing ").is_err());
    assert!(validate_title("trailing.").is_err());
    assert!(validate_title("CON").is_err());
    assert!(validate_title("com1.md").is_err());
    assert!(validate_title("bad:name").is_err());
    assert!(validate_title(&"a".repeat(121)).is_err());
    assert!(validate_title(&"a".repeat(120)).is_ok());
}

#[test]
fn save_image_asset_uses_content_fingerprint_and_deduplicates() {
    let dir = tempdir().unwrap();
    let store = NoteStore::new(dir.path().to_path_buf()).unwrap();
    let sample = b"RIFF\x18\x00\x00\x00WEBPVP8 fake-webp-payload";
    let expected_prefix = format!("img-{}.webp", &crate::sha256_hex(sample)[..16]);

    let (rel1, name1) = store.save_image_asset("image/webp", sample).unwrap();
    assert_eq!(name1, expected_prefix);
    assert_eq!(rel1, format!("assets/{expected_prefix}"));

    // Saving identical bytes again reuses the existing file without creating a duplicate.
    let (rel2, name2) = store.save_image_asset("image/webp", sample).unwrap();
    assert_eq!(rel2, rel1);
    assert_eq!(name2, name1);

    let asset_count = fs::read_dir(dir.path().join("assets")).unwrap().count();
    assert_eq!(asset_count, 1);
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

#[test]
fn ensure_welcome_note_with_english_locale_and_custom_default_prefix() {
    let dir = tempdir().unwrap();
    let store = NoteStore::new(dir.path().to_path_buf()).unwrap();

    let notes = store.ensure_welcome_note_with_locale(true).unwrap();
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].meta.title, "Welcome to DayNote");
    assert!(notes[0].content.contains("Welcome to DayNote"));

    let created = store
        .create_note_with_default_prefix(None, "New Note")
        .unwrap();
    assert_eq!(created.meta.title, "New Note 1");
}

#[test]
fn non_utf8_markdown_does_not_block_startup_and_preserves_tracked_record() {
    let dir = tempdir().unwrap();

    // 1. Untracked GBK file + valid UTF-8 file before first startup
    fs::write(dir.path().join("gbk-untracked.md"), [0xC4, 0xE3, 0xBA, 0xC3]).unwrap();
    fs::write(dir.path().join("valid-note.md"), "# Hello UTF-8\n").unwrap();

    let store = NoteStore::new(dir.path().to_path_buf()).unwrap();
    let cloned = store.clone();

    let notes = store.list_notes().unwrap();
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].meta.title, "valid-note");

    let unreadable = cloned.unreadable_files();
    assert_eq!(unreadable.len(), 1);
    assert_eq!(unreadable[0].file_name, "gbk-untracked.md");
    assert!(cloned.unreadable_note_ids().is_empty());

    // 2. Previously tracked & visible note gets overwritten externally with GBK bytes
    let tracked = store
        .create_note(Some(CreateNoteInput {
            title: Some("tracked-note".into()),
            content: Some("initial utf8".into()),
            ..Default::default()
        }))
        .unwrap();
    assert!(tracked.meta.visible);
    fs::write(dir.path().join("tracked-note.md"), [0xB1, 0xE0, 0xC2, 0xEB]).unwrap();

    // Re-opening store (startup) must succeed without dropping the tracked record from meta.json
    let reopened = NoteStore::new(dir.path().to_path_buf()).unwrap();
    assert!(reopened.unreadable_note_ids().contains(&tracked.meta.id));
    assert_eq!(reopened.unreadable_files().len(), 2);

    let records = load_records(dir.path());
    assert!(
        records.iter().any(|r| r.meta.id == tracked.meta.id),
        "tracked non-UTF-8 note record must be preserved in meta.json"
    );

    // list_notes_strict returns only readable notes and reports the tracked GBK note id
    let (strict_notes, strict_unreadable_ids) = reopened.list_notes_strict().unwrap();
    assert_eq!(strict_notes.len(), 1);
    assert_eq!(strict_notes[0].meta.title, "valid-note");
    assert!(strict_unreadable_ids.contains(&tracked.meta.id));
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
