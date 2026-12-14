use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::error::CoreError;
use crate::model::{DockEdge, Note, NoteColor, NoteMeta};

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
    dock_edge: Option<DockEdge>,
    #[serde(default)]
    created_at: Option<DateTime<Utc>>,
    #[serde(default)]
    updated_at: Option<DateTime<Utc>>,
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

/// Parses a Markdown file with optional YAML frontmatter (`--- ... ---`).
/// Preserves the raw Markdown body verbatim so Obsidian / plain `.md` files remain lossless.
pub fn parse_note_markdown(id_fallback: &str, raw: &str) -> Result<Note, CoreError> {
    let normalized = raw.replace("\r\n", "\n");
    if let Some((yaml_str, body)) = split_frontmatter(&normalized) {
        let fm: RawFrontmatter = if yaml_str.trim().is_empty() {
            RawFrontmatter {
                id: None,
                x: None,
                y: None,
                width: None,
                height: None,
                color: None,
                pinned: None,
                collapsed: None,
                visible: None,
                dock_edge: None,
                created_at: None,
                updated_at: None,
            }
        } else {
            serde_yaml::from_str(yaml_str)?
        };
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
        meta.dock_edge = fm.dock_edge;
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
