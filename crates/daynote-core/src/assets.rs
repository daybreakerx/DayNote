use std::collections::HashSet;
use std::fs;
use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, SystemTime};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_yaml::Value;

use crate::error::CoreError;

/// Default grace period for newly written images during unreferenced asset scans.
pub const DEFAULT_ASSET_CLEANUP_GRACE_PERIOD: Duration = Duration::from_secs(60);

/// Metadata for a single unreferenced image file found inside `<notes_dir>/assets/`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UnreferencedAsset {
    pub file_name: String,
    pub rel_path: String,
    pub size_bytes: u64,
    pub modified_at: String,
}

/// Summary returned by [`scan_unreferenced_assets`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UnreferencedAssetsScan {
    pub items: Vec<UnreferencedAsset>,
    pub total_bytes: u64,
    pub scanned_markdown_count: usize,
    pub skipped_recent_count: usize,
}

pub fn is_supported_image_extension(ext: &str) -> bool {
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "png"
            | "jpg"
            | "jpeg"
            | "webp"
            | "gif"
            | "bmp"
            | "svg"
            | "ico"
            | "avif"
            | "heic"
            | "tif"
            | "tiff"
    )
}

fn is_image_path_str(path: &str) -> bool {
    Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(is_supported_image_extension)
}

fn percent_decode_lossy(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                out.push((hi << 4) | lo);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| input.to_string())
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn strip_query_and_fragment(s: &str) -> &str {
    let end = s
        .find(|c| c == '?' || c == '#')
        .unwrap_or(s.len());
    &s[..end]
}

fn is_external_uri(s: &str) -> bool {
    let lower = s.to_ascii_lowercase();
    lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("data:")
        || lower.starts_with("file:")
        || lower.starts_with("mailto:")
        || lower.starts_with("tel:")
}

fn is_cloud_sync_image_path(path: &str) -> bool {
    Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "png" | "jpg" | "jpeg" | "webp" | "gif"
            )
        })
}

/// Normalizes a Markdown image reference path for cloud sync (stripping Obsidian `|size` suffix,
/// leading `./`, backslashes, and resolving bare filenames into `assets/`).
/// Accepts only cloud-syncable raster extensions (`png|jpg|jpeg|webp|gif`).
pub fn normalize_asset_ref(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || is_external_uri(trimmed) {
        return None;
    }
    let without_pipe = trimmed.split('|').next().unwrap_or(trimmed).trim();
    let without_angle = without_pipe
        .strip_prefix('<')
        .and_then(|s| s.strip_suffix('>'))
        .unwrap_or(without_pipe);
    let without_query = strip_query_and_fragment(without_angle).trim();
    let decoded = percent_decode_lossy(without_query);
    let cleaned = decoded.replace('\\', "/");
    let stripped = cleaned.strip_prefix("./").unwrap_or(&cleaned);
    if stripped.is_empty()
        || stripped.starts_with('/')
        || stripped.contains("..")
        || stripped.contains(':')
        || !is_cloud_sync_image_path(stripped)
    {
        return None;
    }
    if !stripped.contains('/') {
        Some(format!("assets/{stripped}"))
    } else {
        Some(stripped.to_string())
    }
}

/// Resolves a candidate relative reference from a Markdown document located at `doc_rel_dir`
/// (relative to `notes_dir`) into normalized `notes_dir`-relative asset keys.
fn resolve_doc_relative_ref(raw: &str, doc_rel_dir: &Path, out: &mut HashSet<String>) {
    let trimmed = raw.trim();
    if trimmed.is_empty() || is_external_uri(trimmed) {
        return;
    }
    let without_pipe = trimmed.split('|').next().unwrap_or(trimmed).trim();
    let without_angle = without_pipe
        .strip_prefix('<')
        .and_then(|s| s.strip_suffix('>'))
        .unwrap_or(without_pipe);
    let without_query = strip_query_and_fragment(without_angle).trim();
    if without_query.is_empty() {
        return;
    }

    // Consider both raw and percent-decoded variants so literal `%20` filenames also match safely.
    let variants = [
        without_query.replace('\\', "/"),
        percent_decode_lossy(without_query).replace('\\', "/"),
    ];

    for variant in variants {
        let stripped = variant.trim().trim_start_matches("./");
        if stripped.is_empty() || stripped.starts_with('/') || stripped.contains(':') {
            continue;
        }
        // Obsidian shortest-path bare filename (e.g. `![[foo.png]]` from any subfolder)
        if !stripped.contains('/') {
            if is_image_path_str(stripped) {
                out.insert(format!("assets/{}", stripped.to_ascii_lowercase()));
            }
            continue;
        }

        // Resolve relative to the document's directory inside notes_dir
        let joined = if doc_rel_dir.as_os_str().is_empty() {
            PathBuf::from(stripped)
        } else {
            doc_rel_dir.join(stripped)
        };
        if let Some(normalized) = normalize_relative_path(&joined) {
            out.insert(normalized.to_ascii_lowercase());
        }
        // Also accept root-relative `assets/...` references used by Obsidian from nested folders
        if let Some(normalized_root) = normalize_relative_path(Path::new(stripped)) {
            out.insert(normalized_root.to_ascii_lowercase());
        }
    }
}

fn normalize_relative_path(path: &Path) -> Option<String> {
    let mut parts: Vec<String> = Vec::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                parts.pop()?;
            }
            Component::Normal(os) => {
                let s = os.to_str()?;
                if !s.is_empty() {
                    parts.push(s.to_string());
                }
            }
            Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join("/"))
    }
}

fn parse_markdown_link_target(raw_target: &str) -> &str {
    let trimmed = raw_target.trim();
    if trimmed.starts_with('<') {
        return trimmed
            .find('>')
            .map(|idx| &trimmed[..=idx])
            .unwrap_or(trimmed);
    }
    // Strip optional trailing quoted title (`path "title"` or `path 'title'`),
    // while preserving unencoded spaces inside filenames like `assets/photo (1).png`.
    if let Some(quote) = trimmed.chars().last().filter(|&c| c == '"' || c == '\'') {
        let without_end = &trimmed[..trimmed.len() - quote.len_utf8()];
        if let Some(open_idx) = without_end.rfind(quote) {
            let before = &without_end[..open_idx];
            if before.ends_with(|c: char| c.is_whitespace()) {
                return before.trim_end();
            }
        }
    }
    trimmed
}

/// Finds the matching closing `)` for a Markdown link target starting after `(`,
/// tolerating balanced parentheses (e.g. `assets/photo (1).png`) and `<...>`.
fn find_markdown_link_close_paren(s: &str) -> Option<usize> {
    let bytes = s.as_bytes();
    let mut i = 0;
    let mut depth = 0usize;
    let mut in_angle = false;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'\\' && i + 1 < bytes.len() {
            i += 2;
            continue;
        }
        if b == b'\n' || b == b'\r' {
            return None;
        }
        if in_angle {
            if b == b'>' {
                in_angle = false;
            }
            i += 1;
            continue;
        }
        match b {
            b'<' if depth == 0 && bytes[..i].iter().all(|c| c.is_ascii_whitespace()) => {
                in_angle = true
            }
            b'(' => depth += 1,
            b')' => {
                if depth == 0 {
                    return Some(i);
                }
                depth -= 1;
            }
            _ => {}
        }
        i += 1;
    }
    None
}

/// Strips fenced code blocks (```` ``` ```` / `~~~`) and inline code spans (`` `...` ``)
/// so image-like syntax inside code is never extracted as an asset reference.
fn strip_markdown_code(content: &str) -> String {
    let normalized = content.replace("\r\n", "\n").replace('\r', "\n");
    let mut without_fences = String::with_capacity(normalized.len());
    let mut fence: Option<(char, usize)> = None;

    for line in normalized.split('\n') {
        let trimmed_start = line.trim_start_matches(' ');
        let leading_spaces = line.len() - trimmed_start.len();

        if let Some((fence_ch, fence_len)) = fence {
            let run_len = trimmed_start
                .chars()
                .take_while(|&c| c == fence_ch)
                .count();
            let rest = &trimmed_start[run_len..];
            if leading_spaces <= 3 && run_len >= fence_len && rest.trim().is_empty() {
                fence = None;
            }
            without_fences.push('\n');
            continue;
        }

        if leading_spaces <= 3 {
            let first = trimmed_start.chars().next();
            if matches!(first, Some('`') | Some('~')) {
                let ch = first.unwrap();
                let run_len = trimmed_start.chars().take_while(|&c| c == ch).count();
                let info = &trimmed_start[run_len..];
                if run_len >= 3 && (ch == '~' || !info.contains('`')) {
                    fence = Some((ch, run_len));
                    without_fences.push('\n');
                    continue;
                }
            }
        }

        without_fences.push_str(line);
        without_fences.push('\n');
    }

    // Strip inline code spans (`...`, ``...``, etc.)
    let bytes = without_fences.as_bytes();
    let mut out = String::with_capacity(without_fences.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'`' {
            let start = i;
            while i < bytes.len() && bytes[i] == b'`' {
                i += 1;
            }
            let tick_len = i - start;
            // Search for a matching closing run of exact length `tick_len` within the same paragraph
            let mut j = i;
            let mut found_end = None;
            while j < bytes.len() {
                if bytes[j] == b'\n' && j + 1 < bytes.len() && bytes[j + 1] == b'\n' {
                    break;
                }
                if bytes[j] == b'`' {
                    let close_start = j;
                    while j < bytes.len() && bytes[j] == b'`' {
                        j += 1;
                    }
                    if j - close_start == tick_len {
                        found_end = Some(j);
                        break;
                    }
                } else {
                    j += 1;
                }
            }
            if let Some(end) = found_end {
                out.push(' ');
                i = end;
            } else {
                out.push_str(&without_fences[start..i]);
            }
        } else {
            let ch = without_fences[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        }
    }

    out
}

/// Extracts local syncable image reference paths from Markdown content:
/// strips fenced code blocks and inline code spans, supports standard `![alt](path)`
/// (balanced parentheses, `<...>`, optional quoted title) and Obsidian `![[path|size]]`,
/// accepts only `png|jpg|jpeg|webp|gif`, and returns a deduplicated, lexicographically sorted list.
pub fn extract_markdown_image_refs(content: &str) -> Vec<String> {
    let stripped_content = strip_markdown_code(content);
    let content = stripped_content.as_str();
    let mut refs = Vec::new();
    let mut seen = HashSet::new();
    let bytes = content.as_bytes();
    let mut i = 0usize;

    while i < bytes.len() {
        if bytes[i] == b'!'
            && i + 2 < bytes.len()
            && bytes[i + 1] == b'['
            && bytes[i + 2] == b'['
        {
            if let Some(end_rel) = content[i + 3..].find("]]") {
                let inner = &content[i + 3..i + 3 + end_rel];
                if let Some(norm) = normalize_asset_ref(inner) {
                    if seen.insert(norm.clone()) {
                        refs.push(norm);
                    }
                }
                i = i + 3 + end_rel + 2;
                continue;
            }
        } else if bytes[i] == b'!' && i + 1 < bytes.len() && bytes[i + 1] == b'[' {
            // Find the matching `]` for alt text on the same line (respecting backslash escapes)
            let mut j = i + 2;
            let mut close_bracket = None;
            while j < bytes.len() {
                let b = bytes[j];
                if b == b'\\' && j + 1 < bytes.len() {
                    j += 2;
                    continue;
                }
                if b == b'\n' || b == b'\r' {
                    break;
                }
                if b == b']' {
                    close_bracket = Some(j);
                    break;
                }
                j += 1;
            }
            if let Some(cb) = close_bracket {
                if cb + 1 < bytes.len() && bytes[cb + 1] == b'(' {
                    let target_start = cb + 2;
                    if let Some(close_paren) =
                        find_markdown_link_close_paren(&content[target_start..])
                    {
                        let raw_target = &content[target_start..target_start + close_paren];
                        let path_part = parse_markdown_link_target(raw_target);
                        if let Some(norm) = normalize_asset_ref(path_part) {
                            if seen.insert(norm.clone()) {
                                refs.push(norm);
                            }
                        }
                        i = target_start + close_paren + 1;
                        continue;
                    }
                }
            }
        }
        i += 1;
    }

    refs.sort();
    refs
}

fn extract_html_attr_refs(content: &str, doc_rel_dir: &Path, out: &mut HashSet<String>) {
    let lower = content.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let mut i = 0usize;

    while i < bytes.len() {
        if bytes[i] != b'<' {
            i += 1;
            continue;
        }
        let Some(end_rel) = content[i + 1..].find('>') else {
            break;
        };
        let tag_raw = &content[i + 1..i + 1 + end_rel];
        let tag_lower = &lower[i + 1..i + 1 + end_rel];
        let tag_trimmed = tag_lower.trim_start();

        if tag_trimmed.starts_with("img")
            || tag_trimmed.starts_with("source")
            || tag_trimmed.starts_with("a ")
            || tag_trimmed.starts_with("a\t")
            || tag_trimmed.starts_with("a\n")
            || tag_trimmed.starts_with("object")
        {
            for attr in ["src=", "href=", "srcset="] {
                let mut search_from = 0usize;
                while let Some(pos) = tag_lower[search_from..].find(attr) {
                    let val_start = search_from + pos + attr.len();
                    let rest = tag_raw[val_start..].trim_start();
                    let (val, consumed) = if let Some(after_q) = rest.strip_prefix('"') {
                        if let Some(end_q) = after_q.find('"') {
                            (&after_q[..end_q], end_q + 2)
                        } else {
                            (after_q, rest.len())
                        }
                    } else if let Some(after_q) = rest.strip_prefix('\'') {
                        if let Some(end_q) = after_q.find('\'') {
                            (&after_q[..end_q], end_q + 2)
                        } else {
                            (after_q, rest.len())
                        }
                    } else {
                        let end_ws = rest
                            .find(|c: char| c.is_whitespace() || c == '/')
                            .unwrap_or(rest.len());
                        (&rest[..end_ws], end_ws)
                    };

                    if attr == "srcset=" {
                        for candidate in val.split(',') {
                            if let Some(url_part) = candidate.split_whitespace().next() {
                                resolve_doc_relative_ref(url_part, doc_rel_dir, out);
                            }
                        }
                    } else {
                        resolve_doc_relative_ref(val, doc_rel_dir, out);
                    }
                    search_from = val_start + consumed.max(1);
                    if search_from >= tag_lower.len() {
                        break;
                    }
                }
            }
        }

        i = i + 1 + end_rel + 1;
    }
}

fn collect_yaml_value_refs(value: &Value, doc_rel_dir: &Path, out: &mut HashSet<String>) {
    match value {
        Value::String(s) => {
            let trimmed = s.trim();
            // Handle Obsidian wikilinks inside frontmatter strings (e.g. `cover: "[[hero.png]]"`)
            if let Some(inner) = trimmed
                .strip_prefix("![[")
                .or_else(|| trimmed.strip_prefix("[["))
                .and_then(|rest| rest.strip_suffix("]]"))
            {
                resolve_doc_relative_ref(inner, doc_rel_dir, out);
            } else {
                resolve_doc_relative_ref(trimmed, doc_rel_dir, out);
            }
        }
        Value::Sequence(seq) => {
            for item in seq {
                collect_yaml_value_refs(item, doc_rel_dir, out);
            }
        }
        Value::Mapping(map) => {
            for (_, v) in map {
                collect_yaml_value_refs(v, doc_rel_dir, out);
            }
        }
        _ => {}
    }
}

fn extract_frontmatter_refs(content: &str, doc_rel_dir: &Path, out: &mut HashSet<String>) {
    let without_bom = content.strip_prefix('\u{feff}').unwrap_or(content);
    let normalized = without_bom.replace("\r\n", "\n");
    let Some(rest) = normalized.strip_prefix("---\n") else {
        return;
    };
    let yaml_str = if let Some(end_idx) = rest.find("\n---\n") {
        &rest[..end_idx]
    } else if let Some(stripped) = rest.strip_suffix("\n---") {
        stripped
    } else {
        return;
    };
    if yaml_str.trim().is_empty() {
        return;
    }
    if let Ok(parsed) = serde_yaml::from_str::<Value>(yaml_str) {
        collect_yaml_value_refs(&parsed, doc_rel_dir, out);
    }
}

/// Conservatively extracts all local asset references from a Markdown file at `doc_rel_dir`
/// (relative to `notes_dir`), covering Markdown images/links, Obsidian embeds/wikilinks,
/// HTML `<img>`/`<source>`/`<a>` tags, and YAML frontmatter values.
pub fn extract_all_local_asset_refs(content: &str, doc_rel_dir: &Path) -> HashSet<String> {
    let mut out = HashSet::new();

    extract_frontmatter_refs(content, doc_rel_dir, &mut out);
    extract_html_attr_refs(content, doc_rel_dir, &mut out);

    let bytes = content.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        // Obsidian `![[target]]` or `[[target]]`
        if bytes[i] == b'[' && i + 1 < bytes.len() && bytes[i + 1] == b'[' {
            if let Some(end_rel) = content[i + 2..].find("]]") {
                let inner = &content[i + 2..i + 2 + end_rel];
                if !inner.contains('\n') {
                    resolve_doc_relative_ref(inner, doc_rel_dir, &mut out);
                }
                i = i + 2 + end_rel + 2;
                continue;
            }
        }
        // Standard Markdown `![alt](target)` or `[label](target)`
        if bytes[i] == b']' && i + 1 < bytes.len() && bytes[i + 1] == b'(' {
            let target_start = i + 2;
            if let Some(close_paren) = find_markdown_link_close_paren(&content[target_start..]) {
                let raw_target = &content[target_start..target_start + close_paren];
                let path_part = parse_markdown_link_target(raw_target);
                resolve_doc_relative_ref(path_part, doc_rel_dir, &mut out);
                i = target_start + close_paren + 1;
                continue;
            }
        }
        i += 1;
    }

    out
}

fn collect_markdown_files_recursive(
    root: &Path,
    current: &Path,
    out: &mut Vec<PathBuf>,
) -> Result<(), CoreError> {
    let entries = match fs::read_dir(current) {
        Ok(entries) => entries,
        Err(err) if err.kind() == ErrorKind::NotFound => return Ok(()),
        Err(err) if err.kind() == ErrorKind::PermissionDenied => return Ok(()),
        Err(err) => return Err(CoreError::Io(err)),
    };

    for entry in entries {
        let Ok(entry) = entry else {
            continue;
        };
        let file_name_os = entry.file_name();
        let Some(name) = file_name_os.to_str() else {
            continue;
        };
        // Skip hidden directories/files (`.git`, `.daynote`, `.obsidian`, etc.)
        if name.starts_with('.') {
            continue;
        }
        let path = entry.path();
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_symlink() {
            continue;
        }
        if file_type.is_dir() {
            let lower = name.to_ascii_lowercase();
            if lower == "node_modules" || (current == root && lower == "assets") {
                continue;
            }
            collect_markdown_files_recursive(root, &path, out)?;
        } else if file_type.is_file() {
            let lower = name.to_ascii_lowercase();
            if lower.ends_with(".md") || lower.ends_with(".markdown") {
                out.push(path);
            }
        }
    }

    Ok(())
}

/// Scans `<notes_dir>/assets/` for image files not referenced by any Markdown file under
/// `<notes_dir>` (recursively). Images modified within `grace_period` are skipped to avoid
/// deleting freshly pasted or mid-undo images.
pub fn scan_unreferenced_assets(
    notes_dir: &Path,
    grace_period: Duration,
) -> Result<UnreferencedAssetsScan, CoreError> {
    let assets_dir = notes_dir.join("assets");
    if !assets_dir.is_dir() {
        return Ok(UnreferencedAssetsScan::default());
    }

    let mut md_files = Vec::new();
    collect_markdown_files_recursive(notes_dir, notes_dir, &mut md_files)?;

    let mut referenced = HashSet::new();
    for md_path in &md_files {
        let Ok(content) = fs::read_to_string(md_path) else {
            continue;
        };
        let doc_rel_dir = md_path
            .parent()
            .and_then(|p| p.strip_prefix(notes_dir).ok())
            .unwrap_or_else(|| Path::new(""));
        referenced.extend(extract_all_local_asset_refs(&content, doc_rel_dir));
    }

    let now = SystemTime::now();
    let mut items = Vec::new();
    let mut total_bytes = 0u64;
    let mut skipped_recent_count = 0usize;

    for entry in fs::read_dir(&assets_dir)? {
        let Ok(entry) = entry else {
            continue;
        };
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if !file_type.is_file() {
            continue;
        }
        let file_name_os = entry.file_name();
        let Some(file_name) = file_name_os.to_str() else {
            continue;
        };
        if file_name.starts_with('.') || !is_image_path_str(file_name) {
            continue;
        }

        let rel_path = format!("assets/{file_name}");
        if referenced.contains(&rel_path.to_ascii_lowercase()) {
            continue;
        }

        let Ok(meta) = entry.metadata() else {
            continue;
        };
        let modified = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
        let created = meta.created().unwrap_or(SystemTime::UNIX_EPOCH);
        let newest = if created > modified { created } else { modified };

        if !grace_period.is_zero() {
            if let Ok(elapsed) = now.duration_since(newest) {
                if elapsed < grace_period {
                    skipped_recent_count += 1;
                    continue;
                }
            }
        }

        let size_bytes = meta.len();
        total_bytes = total_bytes.saturating_add(size_bytes);
        let modified_at = DateTime::<Utc>::from(modified).to_rfc3339();
        items.push(UnreferencedAsset {
            file_name: file_name.to_string(),
            rel_path,
            size_bytes,
            modified_at,
        });
    }

    // Sort newest unreferenced images first for easy recognition
    items.sort_by(|a, b| {
        b.modified_at
            .cmp(&a.modified_at)
            .then_with(|| a.file_name.cmp(&b.file_name))
    });

    Ok(UnreferencedAssetsScan {
        items,
        total_bytes,
        scanned_markdown_count: md_files.len(),
        skipped_recent_count,
    })
}

/// Validates and resolves a `rel_path` (must be directly inside `<notes_dir>/assets/` and a
/// supported image file) to its canonical filesystem path for safe deletion/trashing.
pub fn resolve_cleanup_asset_path(notes_dir: &Path, rel_path: &str) -> Result<PathBuf, CoreError> {
    let cleaned = rel_path.trim().replace('\\', "/");
    let stripped = cleaned.strip_prefix("./").unwrap_or(&cleaned);
    let Some(file_name) = stripped.strip_prefix("assets/") else {
        return Err(CoreError::InvalidImagePath);
    };
    if file_name.is_empty()
        || file_name.starts_with('.')
        || file_name.contains('/')
        || file_name.contains("..")
        || file_name.contains(':')
        || file_name.contains('\0')
        || !is_image_path_str(file_name)
    {
        return Err(CoreError::InvalidImagePath);
    }

    let assets_dir = notes_dir.join("assets");
    let canonical_assets = fs::canonicalize(&assets_dir)?;
    let candidate = assets_dir.join(file_name);
    let canonical_target = fs::canonicalize(&candidate)?;
    if canonical_target.parent() != Some(canonical_assets.as_path()) || !canonical_target.is_file()
    {
        return Err(CoreError::ImagePathOutOfBounds);
    }
    Ok(canonical_target)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn extracts_markdown_obsidian_html_frontmatter_and_nested_refs() {
        let dir = tempdir().unwrap();
        let assets = dir.path().join("assets");
        fs::create_dir_all(&assets).unwrap();

        for name in [
            "std.png",
            "wiki.webp",
            "html.jpg",
            "fm.png",
            "nested.gif",
            "space pic.png",
            "paren (1).png",
            "orphan.png",
            "orphan-svg.svg",
            "readme.txt", // non-image file in assets/ must be ignored
        ] {
            fs::write(assets.join(name), b"dummy").unwrap();
        }

        // Top-level note with standard, obsidian, html, frontmatter, percent-encoded, and paren refs
        let top_md = "\
---
title: Test
cover: assets/fm.png
gallery:
  - \"[[wiki.webp|300]]\"
---
![alt](assets/std.png)
![space](assets/space%20pic.png)
![p](assets/paren (1).png)
<img src=\"./assets/html.jpg\" width=\"200\" />
";
        fs::write(dir.path().join("top.md"), top_md).unwrap();

        // Nested subfolder note referencing ../assets/nested.gif
        let sub = dir.path().join("vault-sub").join("deep");
        fs::create_dir_all(&sub).unwrap();
        fs::write(sub.join("child.md"), "![nested](../../assets/nested.gif)").unwrap();

        let scan = scan_unreferenced_assets(dir.path(), Duration::ZERO).unwrap();
        assert_eq!(scan.scanned_markdown_count, 2);
        assert_eq!(scan.skipped_recent_count, 0);
        let names: Vec<&str> = scan.items.iter().map(|i| i.file_name.as_str()).collect();
        assert_eq!(names.len(), 2);
        assert!(names.contains(&"orphan.png"));
        assert!(names.contains(&"orphan-svg.svg"));
        assert_eq!(scan.total_bytes, 10);
    }

    #[test]
    fn respects_grace_period_for_newly_written_assets() {
        let dir = tempdir().unwrap();
        let assets = dir.path().join("assets");
        fs::create_dir_all(&assets).unwrap();
        fs::write(assets.join("fresh.png"), b"1234").unwrap();
        fs::write(dir.path().join("note.md"), "no images").unwrap();

        let scan = scan_unreferenced_assets(dir.path(), Duration::from_secs(60)).unwrap();
        assert!(scan.items.is_empty());
        assert_eq!(scan.skipped_recent_count, 1);
    }

    #[test]
    fn resolve_cleanup_asset_path_rejects_traversal_and_non_assets() {
        let dir = tempdir().unwrap();
        let assets = dir.path().join("assets");
        fs::create_dir_all(&assets).unwrap();
        fs::write(assets.join("ok.png"), b"x").unwrap();
        fs::write(dir.path().join("outside.png"), b"x").unwrap();

        assert!(resolve_cleanup_asset_path(dir.path(), "assets/ok.png").is_ok());
        assert!(resolve_cleanup_asset_path(dir.path(), "outside.png").is_err());
        assert!(resolve_cleanup_asset_path(dir.path(), "assets/../outside.png").is_err());
        assert!(resolve_cleanup_asset_path(dir.path(), "assets/not-image.md").is_err());
    }

    #[test]
    fn cloud_sync_extract_markdown_image_refs_matches_shared_vectors() {
        // Appendix A.3 shared cross-platform test vectors (1:1 with DayNote-Cloud)
        assert_eq!(
            extract_markdown_image_refs("![a](assets/Screenshot (1).png)"),
            vec!["assets/Screenshot (1).png"]
        );
        assert_eq!(
            extract_markdown_image_refs("![a](<assets/my photo (2).webp> \"cap\")"),
            vec!["assets/my photo (2).webp"]
        );
        assert_eq!(
            extract_markdown_image_refs("![[img.png|300]] and ![x](./assets/a%20b.jpg)"),
            vec!["assets/a b.jpg", "assets/img.png"]
        );
        assert_eq!(
            extract_markdown_image_refs(
                "```md\n![fake](assets/in-fence.png)\n```\n`![inline](assets/in-code.png)`\n![real](assets/ok.gif)"
            ),
            vec!["assets/ok.gif"]
        );
        assert_eq!(
            extract_markdown_image_refs(
                "![svg](assets/icon.svg) ![trav](../secret.png) ![ext](https://a.com/x.png)"
            ),
            Vec::<String>::new()
        );
        // Also exclude .bmp and tilde fences, guard unmatched backticks across paragraphs,
        // and never misparse a normal link after a standalone `![text]` as an image.
        assert_eq!(
            extract_markdown_image_refs(
                "~~~\n![tilde](assets/in-tilde.png)\n~~~\n![bmp](assets/old.bmp) ![jpeg](assets/pic.JPEG)"
            ),
            vec!["assets/pic.JPEG"]
        );
        assert_eq!(
            extract_markdown_image_refs(
                "stray ` tick\n\n![real](assets/real.png)\n\nanother stray ` tick"
            ),
            vec!["assets/real.png"]
        );
        assert_eq!(
            extract_markdown_image_refs(
                "![not image] text [normal link](assets/link-only.png) ![ok]( <assets/sp (1).png> )"
            ),
            vec!["assets/sp (1).png"]
        );
    }

    #[test]
    fn content_hash_normalizes_crlf_and_lone_cr() {
        let lf = "line1\nline2\nline3\n";
        let crlf = "line1\r\nline2\r\nline3\r\n";
        let lone_cr = "line1\rline2\rline3\r";
        let mixed = "\u{feff}line1\r\nline2\rline3\n";

        assert_eq!(crate::content_hash(lf), crate::content_hash(crlf));
        assert_eq!(crate::content_hash(lf), crate::content_hash(lone_cr));
        assert_eq!(crate::content_hash(lf), crate::content_hash(mixed));
    }
}
