use std::fs;

use tempfile::tempdir;

use crate::*;

use super::{load_records, record_by_id, sha256_hex};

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
