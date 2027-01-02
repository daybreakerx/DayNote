use std::fs;
use std::thread;
use std::time::Duration;

use tempfile::tempdir;

use crate::*;

use super::{
    assert_no_tmp_files, load_records, md_file_names, record_by_id, sha256_hex, write_file,
};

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
