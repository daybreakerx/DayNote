use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum NoteColor {
    #[default]
    Yellow,
    Pink,
    Mint,
    Sky,
    Lavender,
    Graphite,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DockEdge {
    Left,
    Right,
    Top,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DirectorySwitchMode {
    Migrate,
    SwitchOnly,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NoteMeta {
    pub id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default = "default_x")]
    pub x: f64,
    #[serde(default = "default_y")]
    pub y: f64,
    #[serde(default = "default_width")]
    pub width: f64,
    #[serde(default = "default_height")]
    pub height: f64,
    #[serde(default)]
    pub color: NoteColor,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub starred: bool,
    #[serde(default = "default_mcp_visible")]
    pub mcp_visible: bool,
    #[serde(default)]
    pub collapsed: bool,
    #[serde(default = "default_visible")]
    pub visible: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dock_edge: Option<DockEdge>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub folded_headings: Vec<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

fn default_x() -> f64 {
    120.0
}
fn default_y() -> f64 {
    120.0
}
fn default_width() -> f64 {
    320.0
}
fn default_height() -> f64 {
    360.0
}
fn default_visible() -> bool {
    true
}
fn default_mcp_visible() -> bool {
    true
}

impl NoteMeta {
    pub fn new(id: String) -> Self {
        let title = id.clone();
        Self::new_with_title(id, title)
    }

    pub fn new_with_title(id: String, title: String) -> Self {
        let now = Utc::now();
        Self {
            id,
            title,
            x: default_x(),
            y: default_y(),
            width: default_width(),
            height: default_height(),
            color: NoteColor::Yellow,
            pinned: false,
            starred: false,
            mcp_visible: true,
            collapsed: false,
            visible: true,
            dock_edge: None,
            folded_headings: Vec::new(),
            created_at: now,
            updated_at: now,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Note {
    pub meta: NoteMeta,
    pub content: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateNoteInput {
    pub title: Option<String>,
    pub content: Option<String>,
    pub color: Option<NoteColor>,
    pub x: Option<f64>,
    pub y: Option<f64>,
    pub width: Option<f64>,
    pub height: Option<f64>,
    pub pinned: Option<bool>,
    pub starred: Option<bool>,
    pub mcp_visible: Option<bool>,
    pub dock_edge: Option<DockEdge>,
    pub anchor_note_id: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NotePatch {
    pub content: Option<String>,
    pub color: Option<NoteColor>,
    pub x: Option<f64>,
    pub y: Option<f64>,
    pub width: Option<f64>,
    pub height: Option<f64>,
    pub pinned: Option<bool>,
    pub starred: Option<bool>,
    pub mcp_visible: Option<bool>,
    pub collapsed: Option<bool>,
    pub visible: Option<bool>,
    pub folded_headings: Option<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TabGroupMeta {
    pub id: String,
    #[serde(default)]
    pub note_ids: Vec<String>,
    #[serde(default)]
    pub active_note_id: String,
    #[serde(default = "default_x")]
    pub x: f64,
    #[serde(default = "default_y")]
    pub y: f64,
    #[serde(default = "default_width")]
    pub width: f64,
    #[serde(default = "default_height")]
    pub height: f64,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub collapsed: bool,
    #[serde(default = "default_visible")]
    pub visible: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dock_edge: Option<DockEdge>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

fn deserialize_double_option<'de, T, D>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    T: Deserialize<'de>,
    D: serde::Deserializer<'de>,
{
    Deserialize::deserialize(deserializer).map(Some)
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TabGroupPatch {
    pub x: Option<f64>,
    pub y: Option<f64>,
    pub width: Option<f64>,
    pub height: Option<f64>,
    pub pinned: Option<bool>,
    pub collapsed: Option<bool>,
    pub visible: Option<bool>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub dock_edge: Option<Option<DockEdge>>,
    pub active_note_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DetachTabOutcome {
    pub detached_note: Note,
    pub remaining_group: Option<TabGroupMeta>,
    pub dissolved_note: Option<Note>,
}
