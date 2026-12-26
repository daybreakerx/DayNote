use chrono::{DateTime, Utc};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_yaml::{Mapping, Value};
use sha2::{Digest, Sha256};

use crate::error::CoreError;
use crate::model::{DockEdge, Note, NoteColor, NoteMeta};

/// UI/layout fields extracted from legacy DayNote YAML frontmatter.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LegacyFrontmatter {
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub x: Option<f64>,
    #[serde(default)]
    pub y: Option<f64>,
    #[serde(default)]
    pub width: Option<f64>,
    #[serde(default)]
    pub height: Option<f64>,
    #[serde(default)]
    pub color: Option<NoteColor>,
    #[serde(default)]
    pub pinned: Option<bool>,
    #[serde(default)]
    pub collapsed: Option<bool>,
    #[serde(default)]
    pub visible: Option<bool>,
    #[serde(default, alias = "dock_edge")]
    pub dock_edge: Option<DockEdge>,
    #[serde(default, alias = "created_at")]
    pub created_at: Option<DateTime<Utc>>,
    #[serde(default, alias = "updated_at")]
    pub updated_at: Option<DateTime<Utc>>,
}

impl LegacyFrontmatter {
    /// Applies extracted UI/layout fields without changing the note id or title.
    pub fn apply_ui_to_meta(&self, meta: &mut NoteMeta) {
        if let Some(v) = self.x {
            meta.x = v;
        }
        if let Some(v) = self.y {
            meta.y = v;
        }
        if let Some(v) = self.width {
            meta.width = v;
        }
        if let Some(v) = self.height {
            meta.height = v;
        }
        if let Some(v) = self.color {
            meta.color = v;
        }
        if let Some(v) = self.pinned {
            meta.pinned = v;
        }
        if let Some(v) = self.collapsed {
            meta.collapsed = v;
        }
        if let Some(v) = self.visible {
            meta.visible = v;
        }
        meta.dock_edge = self.dock_edge;
        if let Some(v) = self.created_at {
            meta.created_at = v;
        }
        if let Some(v) = self.updated_at {
            meta.updated_at = v;
        }
    }

    /// Applies all extracted legacy fields, including a non-empty legacy id.
    pub fn apply_to_meta(&self, meta: &mut NoteMeta) {
        if let Some(id) = &self.id {
            if !id.is_empty() {
                meta.id = id.clone();
            }
        }
        self.apply_ui_to_meta(meta);
    }
}

fn is_daynote_private_key(key: &str) -> bool {
    matches!(
        key,
        "id" | "x"
            | "y"
            | "width"
            | "height"
            | "color"
            | "pinned"
            | "collapsed"
            | "visible"
            | "dockEdge"
            | "createdAt"
            | "updatedAt"
            | "dock_edge"
            | "created_at"
            | "updated_at"
    )
}

/// Splits optional leading YAML frontmatter (`---\n...\n---\n`, `---\n...\n---`, or `---\n---\n`).
fn split_frontmatter(normalized: &str) -> Option<(&str, &str)> {
    let rest = normalized.strip_prefix("---\n")?;
    if let Some(after_empty) = rest.strip_prefix("---\n") {
        return Some(("", after_empty));
    }
    if rest == "---" {
        return Some(("", ""));
    }
    if let Some(end_idx) = rest.find("\n---\n") {
        return Some((&rest[..end_idx], &rest[end_idx + 5..]));
    }
    if let Some(yaml_str) = rest.strip_suffix("\n---") {
        return Some((yaml_str, ""));
    }
    None
}

fn lookup_value<'a>(map: &'a Mapping, keys: &[&str]) -> Option<&'a Value> {
    for key in keys {
        if let Some(value) = map.get(*key) {
            if !value.is_null() {
                return Some(value);
            }
        }
    }
    None
}

fn parse_field<T: DeserializeOwned>(map: &Mapping, keys: &[&str]) -> Option<T> {
    let value = lookup_value(map, keys)?;
    serde_yaml::from_value(value.clone()).ok()
}

/// Recognizes and strips legacy DayNote YAML frontmatter.
///
/// A block is treated as legacy DayNote metadata only when it is valid YAML and
/// contains at least two known DayNote private fields. User-defined keys (such as
/// `tags`, `aliases` or `author`) are preserved in a serialized frontmatter block;
/// if every key was DayNote-private, the entire block is removed.
pub fn extract_legacy_daynote_frontmatter(raw: &str) -> Option<(LegacyFrontmatter, String)> {
    let without_bom = raw.strip_prefix('\u{feff}').unwrap_or(raw);
    let normalized = without_bom.replace("\r\n", "\n");
    let (yaml_str, body) = split_frontmatter(&normalized)?;
    if yaml_str.trim().is_empty() {
        return None;
    }
    let parsed: Value = serde_yaml::from_str(yaml_str).ok()?;
    let Value::Mapping(mapping) = parsed else {
        return None;
    };

    let mut private_count = 0usize;
    let mut user_map = Mapping::new();
    for (key, value) in &mapping {
        if key.as_str().is_some_and(is_daynote_private_key) {
            private_count += 1;
        } else {
            user_map.insert(key.clone(), value.clone());
        }
    }
    if private_count < 2 {
        return None;
    }

    let legacy = LegacyFrontmatter {
        id: parse_field(&mapping, &["id"]),
        x: parse_field(&mapping, &["x"]),
        y: parse_field(&mapping, &["y"]),
        width: parse_field(&mapping, &["width"]),
        height: parse_field(&mapping, &["height"]),
        color: parse_field(&mapping, &["color"]),
        pinned: parse_field(&mapping, &["pinned"]),
        collapsed: parse_field(&mapping, &["collapsed"]),
        visible: parse_field(&mapping, &["visible"]),
        dock_edge: parse_field(&mapping, &["dockEdge", "dock_edge"]),
        created_at: parse_field(&mapping, &["createdAt", "created_at"]),
        updated_at: parse_field(&mapping, &["updatedAt", "updated_at"]),
    };

    let cleaned = if user_map.is_empty() {
        body.to_string()
    } else {
        let yaml = serde_yaml::to_string(&Value::Mapping(user_map)).ok()?;
        let yaml_trimmed = yaml.trim_end_matches('\n');
        if body.is_empty() {
            format!("---\n{yaml_trimmed}\n---\n")
        } else {
            format!("---\n{yaml_trimmed}\n---\n{body}")
        }
    };

    Some((legacy, cleaned))
}

/// Parses a Markdown file for API compatibility with the previous frontmatter-based core.
/// Plain Markdown (including ordinary user frontmatter) is preserved verbatim; legacy
/// DayNote frontmatter is extracted and stripped.
pub fn parse_note_markdown(id_fallback: &str, raw: &str) -> Result<Note, CoreError> {
    let without_bom = raw.strip_prefix('\u{feff}').unwrap_or(raw);
    let normalized = without_bom.replace("\r\n", "\n");
    if let Some((legacy, cleaned)) = extract_legacy_daynote_frontmatter(&normalized) {
        let id = legacy
            .id
            .clone()
            .filter(|id| !id.is_empty())
            .unwrap_or_else(|| id_fallback.to_string());
        let mut meta = NoteMeta::new_with_title(id, id_fallback.to_string());
        legacy.apply_ui_to_meta(&mut meta);
        return Ok(Note {
            meta,
            content: cleaned,
        });
    }

    Ok(Note {
        meta: NoteMeta::new_with_title(id_fallback.to_string(), id_fallback.to_string()),
        content: normalized,
    })
}

/// Serializes a note as pure Markdown: the body is written verbatim with no DayNote
/// private frontmatter.
pub fn serialize_note_markdown(note: &Note) -> Result<String, CoreError> {
    Ok(note.content.clone())
}

/// Strips leading UTF-8 BOM (`\u{feff}`) and normalizes line endings (`\r\n` and lone `\r` -> `\n`).
pub fn normalize_markdown_content(content: &str) -> String {
    let without_bom = content.strip_prefix('\u{feff}').unwrap_or(content);
    without_bom.replace("\r\n", "\n").replace('\r', "\n")
}

/// Returns the lowercase SHA-256 hex digest of raw bytes.
pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(digest.len() * 2);
    for byte in digest {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

/// Returns the lowercase SHA-256 hex digest of the BOM-stripped, LF-normalized content.
pub fn content_hash(content: &str) -> String {
    let normalized = normalize_markdown_content(content);
    sha256_hex(normalized.as_bytes())
}
