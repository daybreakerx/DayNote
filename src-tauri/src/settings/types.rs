use daynote_core::NoteColor;
use serde::{Deserialize, Serialize};

use crate::i18n::{AppLanguage, ResolvedLanguage};

pub const SETTINGS_CHANGED_EVENT: &str = "daynote://settings-changed";
pub const SETTINGS_WINDOW_LABEL: &str = "settings";

pub const DEFAULT_DOCK_STRIP_WIDTH: u32 = 10;
pub const MIN_DOCK_STRIP_WIDTH: u32 = 2;
pub const MAX_DOCK_STRIP_WIDTH: u32 = 20;

pub const DEFAULT_DOCK_PEEK_WIDTH: u32 = 4;
pub const MIN_DOCK_PEEK_WIDTH: u32 = 2;
pub const MAX_DOCK_PEEK_WIDTH: u32 = 14;

pub const DEFAULT_DOCK_HANDLE_LENGTH: u32 = 52;
pub const MIN_DOCK_HANDLE_LENGTH: u32 = 24;
pub const MAX_DOCK_HANDLE_LENGTH: u32 = 160;

pub const DEFAULT_DOCUMENT_CONTENT_WIDTH: u32 = 768;
pub const MIN_DOCUMENT_CONTENT_WIDTH: u32 = 480;
pub const MAX_DOCUMENT_CONTENT_WIDTH: u32 = 1400;

pub const DEFAULT_NOTE_FONT_SIZE: u32 = 14;
pub const MIN_NOTE_FONT_SIZE: u32 = 11;
pub const MAX_NOTE_FONT_SIZE: u32 = 24;

pub const DEFAULT_DOCUMENT_FONT_SIZE: u32 = 14;
pub const MIN_DOCUMENT_FONT_SIZE: u32 = 11;
pub const MAX_DOCUMENT_FONT_SIZE: u32 = 28;

pub fn clamp_dock_strip_width(width: u32) -> u32 {
    width.clamp(MIN_DOCK_STRIP_WIDTH, MAX_DOCK_STRIP_WIDTH)
}

pub fn clamp_dock_peek_width(width: u32) -> u32 {
    width.clamp(MIN_DOCK_PEEK_WIDTH, MAX_DOCK_PEEK_WIDTH)
}

pub fn clamp_dock_handle_length(length: u32) -> u32 {
    length.clamp(MIN_DOCK_HANDLE_LENGTH, MAX_DOCK_HANDLE_LENGTH)
}

pub fn clamp_document_content_width(width: u32) -> u32 {
    width.clamp(MIN_DOCUMENT_CONTENT_WIDTH, MAX_DOCUMENT_CONTENT_WIDTH)
}

pub fn clamp_note_font_size(size: u32) -> u32 {
    size.clamp(MIN_NOTE_FONT_SIZE, MAX_NOTE_FONT_SIZE)
}

pub fn clamp_document_font_size(size: u32) -> u32 {
    size.clamp(MIN_DOCUMENT_FONT_SIZE, MAX_DOCUMENT_FONT_SIZE)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ShortcutAction {
    NewNote,
    ShowAll,
    HideAll,
    CheatSheet,
}

impl ShortcutAction {
    pub const ALL: [ShortcutAction; 4] = [
        ShortcutAction::NewNote,
        ShortcutAction::ShowAll,
        ShortcutAction::HideAll,
        ShortcutAction::CheatSheet,
    ];
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ShortcutConfig {
    pub new_note: Option<String>,
    pub show_all: Option<String>,
    pub hide_all: Option<String>,
    pub cheat_sheet: Option<String>,
}

impl Default for ShortcutConfig {
    fn default() -> Self {
        Self {
            new_note: Some("CommandOrControl+Alt+N".to_string()),
            show_all: Some("CommandOrControl+Alt+S".to_string()),
            hide_all: None,
            cheat_sheet: Some("CommandOrControl+Alt+Slash".to_string()),
        }
    }
}

impl ShortcutConfig {
    pub fn get(&self, action: ShortcutAction) -> Option<&str> {
        match action {
            ShortcutAction::NewNote => self.new_note.as_deref(),
            ShortcutAction::ShowAll => self.show_all.as_deref(),
            ShortcutAction::HideAll => self.hide_all.as_deref(),
            ShortcutAction::CheatSheet => self.cheat_sheet.as_deref(),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ShortcutRegistrationStatus {
    pub new_note_conflict: Option<String>,
    pub show_all_conflict: Option<String>,
    pub hide_all_conflict: Option<String>,
    pub cheat_sheet_conflict: Option<String>,
}

impl ShortcutRegistrationStatus {
    pub fn get(&self, action: ShortcutAction) -> Option<&str> {
        match action {
            ShortcutAction::NewNote => self.new_note_conflict.as_deref(),
            ShortcutAction::ShowAll => self.show_all_conflict.as_deref(),
            ShortcutAction::HideAll => self.hide_all_conflict.as_deref(),
            ShortcutAction::CheatSheet => self.cheat_sheet_conflict.as_deref(),
        }
    }

    pub fn set(&mut self, action: ShortcutAction, value: Option<String>) {
        match action {
            ShortcutAction::NewNote => self.new_note_conflict = value,
            ShortcutAction::ShowAll => self.show_all_conflict = value,
            ShortcutAction::HideAll => self.hide_all_conflict = value,
            ShortcutAction::CheatSheet => self.cheat_sheet_conflict = value,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ShortcutConflictKind {
    Invalid,
    Duplicate,
    Occupied,
}

impl ShortcutConflictKind {
    pub(super) fn localized_message(self, lang: ResolvedLanguage) -> String {
        match (self, lang) {
            (Self::Invalid, ResolvedLanguage::ZhCn) => "快捷键格式无效".to_string(),
            (Self::Invalid, ResolvedLanguage::En) => "Invalid shortcut format".to_string(),
            (Self::Duplicate, ResolvedLanguage::ZhCn) => "与另一个 DayNote 快捷键重复".to_string(),
            (Self::Duplicate, ResolvedLanguage::En) => {
                "Conflicts with another DayNote shortcut".to_string()
            }
            (Self::Occupied, ResolvedLanguage::ZhCn) => {
                "该快捷键已被系统或其他程序占用，请更换".to_string()
            }
            (Self::Occupied, ResolvedLanguage::En) => {
                "This shortcut is already in use by the system or another app".to_string()
            }
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct ShortcutConflictState {
    new_note: Option<ShortcutConflictKind>,
    show_all: Option<ShortcutConflictKind>,
    hide_all: Option<ShortcutConflictKind>,
    cheat_sheet: Option<ShortcutConflictKind>,
}

impl ShortcutConflictState {
    pub(super) fn get(&self, action: ShortcutAction) -> Option<ShortcutConflictKind> {
        match action {
            ShortcutAction::NewNote => self.new_note,
            ShortcutAction::ShowAll => self.show_all,
            ShortcutAction::HideAll => self.hide_all,
            ShortcutAction::CheatSheet => self.cheat_sheet,
        }
    }

    pub(super) fn set(&mut self, action: ShortcutAction, value: Option<ShortcutConflictKind>) {
        match action {
            ShortcutAction::NewNote => self.new_note = value,
            ShortcutAction::ShowAll => self.show_all = value,
            ShortcutAction::HideAll => self.hide_all = value,
            ShortcutAction::CheatSheet => self.cheat_sheet = value,
        }
    }

    pub(super) fn to_registration_status(&self) -> ShortcutRegistrationStatus {
        self.to_registration_status_for(crate::i18n::current_language())
    }

    pub(super) fn to_registration_status_for(&self, lang: ResolvedLanguage) -> ShortcutRegistrationStatus {
        ShortcutRegistrationStatus {
            new_note_conflict: self.new_note.map(|k| k.localized_message(lang)),
            show_all_conflict: self.show_all.map(|k| k.localized_message(lang)),
            hide_all_conflict: self.hide_all.map(|k| k.localized_message(lang)),
            cheat_sheet_conflict: self.cheat_sheet.map(|k| k.localized_message(lang)),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AutostartMode {
    Registry,
    Msix,
    Unsupported,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DockHideMode {
    #[default]
    Strip,
    Tag,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum NewNoteMode {
    #[default]
    Window,
    Tab,
}

fn default_auto_check_updates() -> bool {
    true
}

fn default_telemetry_enabled() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsSnapshot {
    pub notes_dir: String,
    pub default_notes_dir: String,
    pub is_custom_notes_dir: bool,
    pub env_override_dir: Option<String>,
    pub autostart_enabled: bool,
    pub autostart_supported: bool,
    pub autostart_mode: AutostartMode,
    pub autostart_note: Option<String>,
    pub shortcuts: ShortcutConfig,
    pub shortcut_status: ShortcutRegistrationStatus,
    pub dock_hide_mode: DockHideMode,
    pub dock_strip_width: u32,
    pub dock_peek_width: u32,
    pub dock_handle_length: u32,
    pub default_note_color: NoteColor,
    pub new_note_mode: NewNoteMode,
    pub document_content_width: u32,
    pub note_font_size: u32,
    pub document_font_size: u32,
    pub language: AppLanguage,
    pub resolved_language: ResolvedLanguage,
    #[serde(default = "default_auto_check_updates")]
    pub auto_check_updates: bool,
    #[serde(default)]
    pub auto_download_updates: bool,
    #[serde(default)]
    pub receive_beta_updates: bool,
    #[serde(default)]
    pub notified_update_version: Option<String>,
    #[serde(default)]
    pub skipped_update_version: Option<String>,
    #[serde(default)]
    pub welcome_cloud_guide_dismissed: bool,
    #[serde(default = "default_telemetry_enabled")]
    pub telemetry_enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub corrupt_settings_notice: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShortcutCheckResult {
    pub available: bool,
    pub conflict_reason: Option<String>,
}

impl ShortcutCheckResult {
    pub(super) fn unavailable(reason: &str) -> Self {
        Self {
            available: false,
            conflict_reason: Some(reason.to_string()),
        }
    }

    pub(super) fn available() -> Self {
        Self {
            available: true,
            conflict_reason: None,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(super) struct PersistedSettings {
    pub(super) notes_dir: Option<String>,
    pub(super) shortcuts: ShortcutConfig,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) dev_autostart_enabled: Option<bool>,
    #[serde(default)]
    pub(super) autostart_initialized: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) dock_hide_mode: Option<DockHideMode>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) dock_strip_width: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) dock_peek_width: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) dock_handle_length: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) default_note_color: Option<NoteColor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) new_note_mode: Option<NewNoteMode>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) document_content_width: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) note_font_size: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) document_font_size: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) language: Option<AppLanguage>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) auto_check_updates: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) auto_download_updates: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) receive_beta_updates: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) notified_update_version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) skipped_update_version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) onboarding_account_shown: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) welcome_cloud_guide_dismissed: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) telemetry_enabled: Option<bool>,
}

