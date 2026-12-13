use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::error::CoreError;
use crate::model::{Note, NoteColor, NoteMeta};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawFrontmatter {
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    x: Option<f64>,
    #[serde(default)]
    y: Option<f64>,
    #[serde(default)]
    width: Option<f64>,
    #[serde(default)]
    height: Option<f64>,
    #[serde(default)]
    color: Option<NoteColor>,
    #[serde(default)]
    pinned: Option<bool>,
    #[serde(default)]
    collapsed: Option<bool>,
    #[serde(default)]
    visible: Option<bool>,
    #[serde(default)]
    created_at: Option<DateTime<Utc>>,
    #[serde(default)]
    updated_at: Option<DateTime<Utc>>,
}

/// Parses a Markdown file with optional YAML frontmatter (`--- ... ---`).
/// Preserves the raw Markdown body verbatim so Obsidian / plain `.md` files remain lossless.
pub fn parse_note_markdown(id_fallback: &str, raw: &str) -> Result<Note, CoreError> {
    let normalized = raw.replace("\r\n", "\n");
    if let Some(rest) = normalized.strip_prefix("---\n") {
        if let Some(end_idx) = rest.find("\n---\n") {
            let yaml_str = &rest[..end_idx];
            let body = &rest[end_idx + 5..];
            let fm: RawFrontmatter = serde_yaml::from_str(yaml_str)?;
            let mut meta = NoteMeta::new(fm.id.unwrap_or_else(|| id_fallback.to_string()));
            if let Some(v) = fm.x {
                meta.x = v;
            }
            if let Some(v) = fm.y {
                meta.y = v;
            }
            if let Some(v) = fm.width {
                meta.width = v;
            }
            if let Some(v) = fm.height {
                meta.height = v;
            }
            if let Some(v) = fm.color {
                meta.color = v;
            }
            if let Some(v) = fm.pinned {
                meta.pinned = v;
            }
            if let Some(v) = fm.collapsed {
                meta.collapsed = v;
            }
            if let Some(v) = fm.visible {
                meta.visible = v;
            }
            if let Some(v) = fm.created_at {
                meta.created_at = v;
            }
            if let Some(v) = fm.updated_at {
                meta.updated_at = v;
            }
            return Ok(Note {
                meta,
                content: body.to_string(),
            });
        }
    }

    // Plain Markdown file without frontmatter (e.g. created externally in Obsidian)
    Ok(Note {
        meta: NoteMeta::new(id_fallback.to_string()),
        content: normalized,
    })
}

/// Serializes a Note back to YAML frontmatter + verbatim Markdown body.
pub fn serialize_note_markdown(note: &Note) -> Result<String, CoreError> {
    let yaml = serde_yaml::to_string(&note.meta)?;
    let yaml_trimmed = yaml.trim_end_matches('\n');
    Ok(format!("---\n{yaml_trimmed}\n---\n{}", note.content))
}
