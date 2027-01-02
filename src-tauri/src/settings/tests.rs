use std::fs;

use crate::i18n::ResolvedLanguage;

use super::types::ShortcutConflictKind;
use super::*;

#[test]
fn default_shortcut_config_matches_frontend_contract() {
    let config = ShortcutConfig::default();
    assert_eq!(
        config.new_note.as_deref(),
        Some("CommandOrControl+Alt+N")
    );
    assert_eq!(config.show_all.as_deref(), Some("CommandOrControl+Alt+S"));
    assert_eq!(config.hide_all, None);
    assert_eq!(
        config.cheat_sheet.as_deref(),
        Some("CommandOrControl+Alt+Slash")
    );

    let value = serde_json::to_value(&config).expect("serialize shortcut config");
    assert_eq!(
        value,
        serde_json::json!({
            "newNote": "CommandOrControl+Alt+N",
            "showAll": "CommandOrControl+Alt+S",
            "hideAll": null,
            "cheatSheet": "CommandOrControl+Alt+Slash"
        })
    );
}

#[test]
fn settings_snapshot_serializes_exact_camel_case_fields() {
    let snapshot = SettingsSnapshot {
        notes_dir: "C:/notes".to_string(),
        default_notes_dir: "C:/default/notes".to_string(),
        is_custom_notes_dir: true,
        env_override_dir: None,
        autostart_enabled: false,
        autostart_supported: true,
        autostart_mode: AutostartMode::Registry,
        autostart_note: None,
        shortcuts: ShortcutConfig::default(),
        shortcut_status: ShortcutRegistrationStatus {
            new_note_conflict: Some("occupied".to_string()),
            show_all_conflict: None,
            hide_all_conflict: None,
            cheat_sheet_conflict: None,
        },
        dock_hide_mode: DockHideMode::Strip,
        dock_strip_width: DEFAULT_DOCK_STRIP_WIDTH,
        dock_peek_width: DEFAULT_DOCK_PEEK_WIDTH,
        dock_handle_length: DEFAULT_DOCK_HANDLE_LENGTH,
        default_note_color: NoteColor::Mint,
        new_note_mode: NewNoteMode::Tab,
        document_content_width: DEFAULT_DOCUMENT_CONTENT_WIDTH,
        note_font_size: DEFAULT_NOTE_FONT_SIZE,
        document_font_size: DEFAULT_DOCUMENT_FONT_SIZE,
        language: AppLanguage::System,
        resolved_language: ResolvedLanguage::En,
        auto_check_updates: true,
        auto_download_updates: false,
        receive_beta_updates: false,
        notified_update_version: Some("0.2.4".to_string()),
        skipped_update_version: Some("0.2.3".to_string()),
        welcome_cloud_guide_dismissed: true,
        telemetry_enabled: true,
        corrupt_settings_notice: None,
    };
    let value = serde_json::to_value(&snapshot).expect("serialize settings snapshot");
    assert_eq!(value["notesDir"], "C:/notes");
    assert_eq!(value["defaultNotesDir"], "C:/default/notes");
    assert_eq!(value["isCustomNotesDir"], true);
    assert!(value.get("envOverrideDir").is_some());
    assert_eq!(value["autostartEnabled"], false);
    assert_eq!(value["autostartSupported"], true);
    assert_eq!(value["autostartMode"], "registry");
    assert!(value.get("autostartNote").is_some());
    assert_eq!(value["shortcutStatus"]["newNoteConflict"], "occupied");
    assert!(value["shortcutStatus"].get("showAllConflict").is_some());
    assert!(value["shortcutStatus"].get("hideAllConflict").is_some());
    assert!(value["shortcutStatus"].get("cheatSheetConflict").is_some());
    assert_eq!(value["dockHideMode"], "strip");
    assert_eq!(value["dockStripWidth"], DEFAULT_DOCK_STRIP_WIDTH);
    assert_eq!(value["dockPeekWidth"], DEFAULT_DOCK_PEEK_WIDTH);
    assert_eq!(value["dockHandleLength"], DEFAULT_DOCK_HANDLE_LENGTH);
    assert_eq!(value["defaultNoteColor"], "mint");
    assert_eq!(value["newNoteMode"], "tab");
    assert_eq!(value["documentContentWidth"], DEFAULT_DOCUMENT_CONTENT_WIDTH);
    assert_eq!(value["noteFontSize"], DEFAULT_NOTE_FONT_SIZE);
    assert_eq!(value["documentFontSize"], DEFAULT_DOCUMENT_FONT_SIZE);
    assert_eq!(value["language"], "system");
    assert_eq!(value["resolvedLanguage"], "en");
    assert_eq!(value["autoCheckUpdates"], true);
    assert_eq!(value["autoDownloadUpdates"], false);
    assert_eq!(value["notifiedUpdateVersion"], "0.2.4");
    assert_eq!(value["skippedUpdateVersion"], "0.2.3");
}

#[test]
fn notes_dir_resolution_prefers_env_then_custom_then_default() {
    let default = PathBuf::from("/default/notes");
    let custom = PathBuf::from("/custom/notes");
    let env_dir = PathBuf::from("/env/notes");

    assert_eq!(
        resolve_notes_dir(Some(&env_dir), Some(&custom), &default),
        env_dir
    );
    assert_eq!(resolve_notes_dir(None, Some(&custom), &default), custom);
    assert_eq!(resolve_notes_dir(None, None, &default), default);
}

#[test]
fn duplicate_detection_handles_raw_and_parsed_aliases() {
    let same_raw = ShortcutConfig {
        new_note: Some("Ctrl+Alt+N".to_string()),
        show_all: Some(" ctrl+alt+n ".to_string()),
        hide_all: None,
        cheat_sheet: None,
    };
    assert!(has_duplicate_shortcuts(&same_raw));

    let alias_order = ShortcutConfig {
        new_note: Some("Ctrl+Alt+N".to_string()),
        show_all: Some("Alt+Ctrl+N".to_string()),
        hide_all: None,
        cheat_sheet: None,
    };
    assert!(has_duplicate_shortcuts(&alias_order));

    let distinct = ShortcutConfig {
        new_note: Some("Ctrl+Alt+N".to_string()),
        show_all: Some("Ctrl+Alt+S".to_string()),
        hide_all: None,
        cheat_sheet: Some("Ctrl+Alt+Slash".to_string()),
    };
    assert!(!has_duplicate_shortcuts(&distinct));
}

#[test]
fn shortcut_action_serialization_matches_frontend() {
    assert_eq!(
        serde_json::to_value(ShortcutAction::NewNote).unwrap(),
        serde_json::json!("newNote")
    );
    assert_eq!(
        serde_json::to_value(ShortcutAction::ShowAll).unwrap(),
        serde_json::json!("showAll")
    );
    assert_eq!(
        serde_json::to_value(ShortcutAction::HideAll).unwrap(),
        serde_json::json!("hideAll")
    );
    assert_eq!(
        serde_json::to_value(ShortcutAction::CheatSheet).unwrap(),
        serde_json::json!("cheatSheet")
    );
    let result = ShortcutCheckResult::unavailable("invalid shortcut");
    assert_eq!(
        serde_json::to_value(&result).unwrap(),
        serde_json::json!({
            "available": false,
            "conflictReason": "invalid shortcut"
        })
    );

    let mut conflict_state = ShortcutConflictState::default();
    conflict_state.set(ShortcutAction::NewNote, Some(ShortcutConflictKind::Occupied));
    assert_eq!(
        conflict_state
            .to_registration_status_for(ResolvedLanguage::ZhCn)
            .new_note_conflict
            .as_deref(),
        Some("该快捷键已被系统或其他程序占用，请更换")
    );
    assert_eq!(
        conflict_state
            .to_registration_status_for(ResolvedLanguage::En)
            .new_note_conflict
            .as_deref(),
        Some("This shortcut is already in use by the system or another app")
    );
}

#[test]
fn persisted_settings_round_trip_and_atomic_write() {
    let unique = format!(
        "daynote-settings-test-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    );
    let dir = std::env::temp_dir().join(unique);
    let path = dir.join("settings.json");
    let persisted = PersistedSettings {
        notes_dir: Some("/custom/notes".to_string()),
        shortcuts: ShortcutConfig {
            new_note: Some("Ctrl+Alt+N".to_string()),
            show_all: None,
            hide_all: Some("Ctrl+Alt+H".to_string()),
            cheat_sheet: Some("Ctrl+Alt+Slash".to_string()),
        },
        dev_autostart_enabled: None,
        autostart_initialized: true,
        dock_hide_mode: Some(DockHideMode::Tag),
        dock_strip_width: Some(14),
        dock_peek_width: Some(12),
        dock_handle_length: Some(80),
        default_note_color: Some(NoteColor::Sky),
        new_note_mode: Some(NewNoteMode::Tab),
        document_content_width: Some(920),
        note_font_size: Some(16),
        document_font_size: Some(18),
        language: Some(AppLanguage::En),
        auto_check_updates: Some(false),
        auto_download_updates: Some(true),
        receive_beta_updates: Some(true),
        notified_update_version: Some("0.2.5".to_string()),
        skipped_update_version: Some("0.2.4".to_string()),
        onboarding_account_shown: Some(true),
        welcome_cloud_guide_dismissed: Some(false),
        telemetry_enabled: Some(false),
    };
    let json = serde_json::to_string_pretty(&persisted).unwrap();
    atomic_write_text(&path, &json).expect("atomic write settings");
    let leftover_tmp: Vec<_> = std::fs::read_dir(path.parent().unwrap())
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
        .collect();
    assert!(leftover_tmp.is_empty());
    let (loaded, corrupt_notice) = load_persisted_settings(&path);
    assert!(corrupt_notice.is_none());
    assert_eq!(loaded.notes_dir.as_deref(), Some("/custom/notes"));
    assert_eq!(loaded.shortcuts, persisted.shortcuts);
    assert!(loaded.autostart_initialized);
    assert_eq!(loaded.dock_hide_mode, Some(DockHideMode::Tag));
    assert_eq!(loaded.dock_strip_width, Some(14));
    assert_eq!(loaded.dock_peek_width, Some(12));
    assert_eq!(loaded.dock_handle_length, Some(80));
    assert_eq!(loaded.default_note_color, Some(NoteColor::Sky));
    assert_eq!(loaded.new_note_mode, Some(NewNoteMode::Tab));
    assert_eq!(loaded.document_content_width, Some(920));
    assert_eq!(loaded.note_font_size, Some(16));
    assert_eq!(loaded.document_font_size, Some(18));
    assert_eq!(loaded.language, Some(AppLanguage::En));
    assert_eq!(loaded.auto_check_updates, Some(false));
    assert_eq!(loaded.auto_download_updates, Some(true));
    assert_eq!(loaded.notified_update_version.as_deref(), Some("0.2.5"));
    assert_eq!(loaded.skipped_update_version.as_deref(), Some("0.2.4"));
    assert_eq!(clamp_dock_strip_width(0), MIN_DOCK_STRIP_WIDTH);
    assert_eq!(clamp_dock_strip_width(99), MAX_DOCK_STRIP_WIDTH);
    assert_eq!(clamp_dock_peek_width(1), MIN_DOCK_PEEK_WIDTH);
    assert_eq!(clamp_dock_peek_width(20), MAX_DOCK_PEEK_WIDTH);
    assert_eq!(clamp_dock_handle_length(10), MIN_DOCK_HANDLE_LENGTH);
    assert_eq!(clamp_dock_handle_length(999), MAX_DOCK_HANDLE_LENGTH);
    assert_eq!(
        clamp_document_content_width(100),
        MIN_DOCUMENT_CONTENT_WIDTH
    );
    assert_eq!(
        clamp_document_content_width(9999),
        MAX_DOCUMENT_CONTENT_WIDTH
    );
    assert_eq!(clamp_note_font_size(4), MIN_NOTE_FONT_SIZE);
    assert_eq!(clamp_note_font_size(99), MAX_NOTE_FONT_SIZE);
    assert_eq!(clamp_document_font_size(4), MIN_DOCUMENT_FONT_SIZE);
    assert_eq!(clamp_document_font_size(99), MAX_DOCUMENT_FONT_SIZE);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn corrupt_settings_json_is_backed_up_and_reported() {
    let dir = std::env::temp_dir().join(format!(
        "daynote-settings-corrupt-{}",
        uuid::Uuid::new_v4().simple()
    ));
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("settings.json");
    fs::write(&path, "{ invalid json").unwrap();

    let (loaded, notice) = load_persisted_settings(&path);
    assert!(loaded.notes_dir.is_none());
    let backup_name = notice.expect("should report corrupt backup file");
    assert!(backup_name.starts_with("settings.json.corrupt-"));
    assert!(dir.join(&backup_name).is_file());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn dock_hide_mode_defaults_to_strip_and_serializes_lowercase() {
    assert_eq!(DockHideMode::default(), DockHideMode::Strip);
    assert_eq!(
        serde_json::to_value(DockHideMode::Strip).unwrap(),
        serde_json::json!("strip")
    );
    assert_eq!(
        serde_json::to_value(DockHideMode::Tag).unwrap(),
        serde_json::json!("tag")
    );
    assert_eq!(
        serde_json::from_str::<DockHideMode>(r#""strip""#).unwrap(),
        DockHideMode::Strip
    );
    assert_eq!(
        serde_json::from_str::<DockHideMode>(r#""tag""#).unwrap(),
        DockHideMode::Tag
    );
}

#[test]
fn legacy_settings_json_clamps_old_peek_width_and_defaults_new_fields() {
    let legacy_json = r#"{"dockPeekWidth": 20}"#;
    let loaded: PersistedSettings = serde_json::from_str(legacy_json).unwrap();
    assert_eq!(
        loaded.dock_peek_width.map(clamp_dock_peek_width),
        Some(MAX_DOCK_PEEK_WIDTH)
    );
    assert_eq!(loaded.dock_hide_mode, None);
    assert_eq!(loaded.dock_strip_width, None);
    assert_eq!(loaded.dock_handle_length, None);
    assert_eq!(loaded.default_note_color, None);
    assert_eq!(loaded.new_note_mode, None);
    assert!(!loaded.autostart_initialized);
    assert_eq!(loaded.document_content_width, None);
    assert_eq!(loaded.note_font_size, None);
    assert_eq!(loaded.document_font_size, None);
    assert_eq!(loaded.auto_check_updates, None);
    assert_eq!(loaded.auto_download_updates, None);
    assert_eq!(loaded.notified_update_version, None);
    assert_eq!(loaded.skipped_update_version, None);
    assert_eq!(NewNoteMode::default(), NewNoteMode::Window);
}

#[test]
fn autostart_initialized_defaults_false_for_legacy_and_persists_true() {
    let legacy: PersistedSettings = serde_json::from_str("{}").unwrap();
    assert!(!legacy.autostart_initialized);

    let initialized: PersistedSettings =
        serde_json::from_str(r#"{"autostartInitialized": true}"#).unwrap();
    assert!(initialized.autostart_initialized);
    let serialized = serde_json::to_value(&initialized).unwrap();
    assert_eq!(serialized["autostartInitialized"], true);
}

#[test]
fn legacy_settings_json_populates_default_cheat_sheet_shortcut() {
    let legacy_json = r#"{
        "shortcuts": {
            "newNote": "CommandOrControl+Alt+N",
            "showAll": "CommandOrControl+Alt+S",
            "hideAll": null
        }
    }"#;
    let loaded: PersistedSettings = serde_json::from_str(legacy_json).unwrap();
    assert_eq!(
        loaded.shortcuts.cheat_sheet.as_deref(),
        Some("CommandOrControl+Alt+Slash")
    );

    let cleared_json = r#"{
        "shortcuts": {
            "newNote": "CommandOrControl+Alt+N",
            "showAll": null,
            "hideAll": null,
            "cheatSheet": null
        }
    }"#;
    let cleared: PersistedSettings = serde_json::from_str(cleared_json).unwrap();
    assert_eq!(cleared.shortcuts.cheat_sheet, None);
}

#[test]
fn onboarding_flags_only_trigger_on_fresh_install_without_account_history() {
    // Fresh install, never logged in
    assert_eq!(resolve_onboarding_flags(false, false, None, None), (false, false));

    // Existing user upgrading (settings.json already existed, fields absent)
    assert_eq!(resolve_onboarding_flags(true, false, None, None), (true, true));

    // Fresh settings.json but account history exists
    assert_eq!(resolve_onboarding_flags(false, true, None, None), (true, true));

    // Explicit persisted values respected when not logged in
    assert_eq!(
        resolve_onboarding_flags(true, false, Some(true), Some(false)),
        (true, false)
    );
    assert_eq!(
        resolve_onboarding_flags(true, false, Some(true), Some(true)),
        (true, true)
    );
}
