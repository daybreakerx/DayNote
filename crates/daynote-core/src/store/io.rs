use std::collections::HashSet;
use std::fs;
use std::io::ErrorKind;
use std::path::Path;
use std::thread;
use std::time::Duration;

use uuid::Uuid;

use crate::error::CoreError;
use crate::markdown::sha256_hex;
use crate::meta_store::{atomic_write, NoteRecord};
use crate::model::TabGroupMeta;

use super::NoteStore;

impl NoteStore {
    pub fn save_image_asset(
        &self,
        mime_type: &str,
        bytes: &[u8],
    ) -> Result<(String, String), CoreError> {
        const MAX_IMAGE_BYTES: usize = 20 * 1024 * 1024;
        if bytes.is_empty() {
            return Err(CoreError::EmptyImage);
        }
        if bytes.len() > MAX_IMAGE_BYTES {
            return Err(CoreError::ImageTooLarge);
        }
        let ext = extension_for_image_mime(mime_type)
            .ok_or_else(|| CoreError::UnsupportedImageFormat(mime_type.to_string()))?;
        let assets_dir = self.notes_dir.join("assets");
        fs::create_dir_all(&assets_dir)?;

        let digest = sha256_hex(bytes);
        let preferred_name = format!("img-{}.{ext}", &digest[..16]);
        let preferred_path = assets_dir.join(&preferred_name);

        // 1. Reuse preferred fingerprint file if it already exists with identical content.
        if preferred_path.is_file() {
            if let Ok(existing) = fs::read(&preferred_path) {
                if sha256_hex(&existing) == digest {
                    return Ok((format!("assets/{preferred_name}"), preferred_name));
                }
            }
        }

        // 2. Deduplicate against any existing asset file in `assets/` with the same SHA-256.
        if let Ok(entries) = fs::read_dir(&assets_dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if !path.is_file() {
                    continue;
                }
                if let Ok(meta) = entry.metadata() {
                    if meta.len() != bytes.len() as u64 {
                        continue;
                    }
                }
                if let Ok(existing) = fs::read(&path) {
                    if sha256_hex(&existing) == digest {
                        if let Some(existing_name) = path.file_name().and_then(|n| n.to_str()) {
                            return Ok((
                                format!("assets/{existing_name}"),
                                existing_name.to_string(),
                            ));
                        }
                    }
                }
            }
        }

        // 3. Avoid overwriting a colliding prefix (extremely unlikely) by extending hash length.
        let file_name = if preferred_path.exists() {
            format!("img-{}.{ext}", &digest[..32])
        } else {
            preferred_name
        };
        let target_path = assets_dir.join(&file_name);
        atomic_write(&target_path, bytes)?;

        Ok((format!("assets/{file_name}"), file_name))
    }

    pub fn read_image_asset(&self, rel_path: &str) -> Result<(String, Vec<u8>), CoreError> {
        const MAX_IMAGE_BYTES: u64 = 20 * 1024 * 1024;
        let sanitized = sanitize_relative_asset_path(rel_path)
            .ok_or(CoreError::InvalidImagePath)?;

        let mut candidate = self.notes_dir.join(&sanitized);
        if !candidate.exists() && !sanitized.contains('/') {
            let fallback = self.notes_dir.join("assets").join(&sanitized);
            if fallback.exists() {
                candidate = fallback;
            }
        }

        let canonical_root = fs::canonicalize(&self.notes_dir)?;
        let canonical_target = fs::canonicalize(&candidate)?;
        if !canonical_target.starts_with(&canonical_root) {
            return Err(CoreError::ImagePathOutOfBounds);
        }

        let ext = canonical_target
            .extension()
            .and_then(|s| s.to_str())
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default();
        let mime = mime_for_image_extension(&ext)
            .ok_or(CoreError::UnsupportedImageFileType)?;

        let meta = fs::metadata(&canonical_target)?;
        if meta.len() > MAX_IMAGE_BYTES {
            return Err(CoreError::ImageTooLarge);
        }

        let bytes = fs::read(&canonical_target)?;
        Ok((mime.to_string(), bytes))
    }

    pub(super) fn rename_file_on_disk(
        &self,
        old_path: &Path,
        new_path: &Path,
        case_only_windows: bool,
    ) -> Result<(), CoreError> {
        match rename_with_retry(old_path, new_path) {
            Ok(()) => Ok(()),
            Err(first_err) => {
                if case_only_windows {
                    let tmp = self.notes_dir.join(format!(
                        ".daynote-rename-{}.tmp",
                        Uuid::new_v4().simple()
                    ));
                    if rename_with_retry(old_path, &tmp).is_ok() {
                        match rename_with_retry(&tmp, new_path) {
                            Ok(()) => return Ok(()),
                            Err(err) => {
                                let _ = rename_with_retry(&tmp, old_path);
                                return Err(CoreError::Io(err));
                            }
                        }
                    }
                }
                Err(CoreError::Io(first_err))
            }
        }
    }
}

pub(super) fn is_valid_note_id(id: &str) -> bool {
    !id.is_empty()
        && !id.contains('/')
        && !id.contains('\\')
        && !id.contains("..")
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

pub(super) fn validate_note_id(id: &str) -> Result<(), CoreError> {
    if is_valid_note_id(id) {
        Ok(())
    } else {
        Err(CoreError::InvalidId(id.to_string()))
    }
}

fn is_reserved_device_name(title: &str) -> bool {
    let base = title.split('.').next().unwrap_or(title).trim_end_matches(' ');
    let upper = base.to_ascii_uppercase();
    if matches!(upper.as_str(), "CON" | "PRN" | "AUX" | "NUL") {
        return true;
    }
    for prefix in ["COM", "LPT"] {
        if let Some(rest) = upper.strip_prefix(prefix) {
            if rest.len() == 1 {
                let byte = rest.as_bytes()[0];
                if (b'1'..=b'9').contains(&byte) {
                    return true;
                }
            }
        }
    }
    false
}

/// Validates a note title against DayNote's cross-platform file-naming rules
/// (1:1 aligned with DayNote Cloud `validateNoteTitle`).
pub fn validate_title(title: &str) -> Result<(), CoreError> {
    let invalid = title.is_empty()
        || title.trim().is_empty()
        || title == "."
        || title == ".."
        || title.starts_with('.')
        || title.starts_with(' ')
        || title.ends_with(' ')
        || title.ends_with('.')
        || title.chars().count() > 120
        || title.chars().any(|c| {
            c.is_control()
                || matches!(
                    c,
                    '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|'
                )
        })
        || is_reserved_device_name(title);
    if invalid {
        Err(CoreError::InvalidTitle(title.to_string()))
    } else {
        Ok(())
    }
}

pub(super) fn format_file_name(title: &str) -> String {
    format!("{title}.md")
}

pub(super) fn title_from_file_name(file_name: &str) -> String {
    file_name
        .strip_suffix(".md")
        .unwrap_or(file_name)
        .to_string()
}

#[cfg(windows)]
pub(super) fn name_conflicts(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

#[cfg(not(windows))]
pub(super) fn name_conflicts(a: &str, b: &str) -> bool {
    a == b
}

pub(super) fn normalize_record(record: &mut NoteRecord) -> bool {
    let mut changed = false;
    if record.meta.title.is_empty() {
        let title = if !record.file_name.is_empty() {
            title_from_file_name(&record.file_name)
        } else {
            record.meta.id.clone()
        };
        record.meta.title = title;
        changed = true;
    }
    if record.file_name.is_empty() {
        record.file_name = format_file_name(&record.meta.title);
        changed = true;
    }
    changed
}

pub(super) fn update_record_file_id(record: &mut NoteRecord, file_id: &Option<String>) -> bool {
    if file_id.is_some() || record.file_id.is_none() {
        if record.file_id != *file_id {
            record.file_id = file_id.clone();
            return true;
        }
    }
    false
}

pub(super) fn find_record_index(records: &[NoteRecord], id: &str) -> Result<usize, CoreError> {
    records
        .iter()
        .position(|record| record.meta.id == id)
        .ok_or_else(|| CoreError::NotFound(id.to_string()))
}

pub(super) fn find_group_index(groups: &[TabGroupMeta], id: &str) -> Result<usize, CoreError> {
    groups
        .iter()
        .position(|group| group.id == id)
        .ok_or_else(|| CoreError::NotFound(id.to_string()))
}

pub(super) fn generate_unique_id(used: &mut HashSet<String>) -> String {
    loop {
        let id = Uuid::new_v4().to_string();
        if used.insert(id.clone()) {
            return id;
        }
    }
}

fn is_transient_lock_error(err: &std::io::Error) -> bool {
    if err.kind() == ErrorKind::PermissionDenied {
        return true;
    }
    #[cfg(windows)]
    if matches!(err.raw_os_error(), Some(5 | 32 | 33)) {
        // 5 = ERROR_ACCESS_DENIED, 32 = ERROR_SHARING_VIOLATION, 33 = ERROR_LOCK_VIOLATION
        return true;
    }
    false
}

pub(super) enum ScanReadResult {
    Content(String),
    NotFound,
    InvalidUtf8(String),
}

/// Reads a Markdown file during `scan_disk`.
///
/// - `NotFound` returns `Ok(ScanReadResult::NotFound)` so a concurrently deleted file is safely skipped.
/// - `InvalidData` (non-UTF-8) returns `Ok(ScanReadResult::InvalidUtf8(_))` so scanning continues
///   while preserving any tracked record in `.daynote/meta.json`.
/// - Transient sharing/permission locks are retried up to 3 times with short backoff.
/// - Any persistent read error returns `Err` to abort `sync_directory` without dropping
///   records from `.daynote/meta.json`.
pub(super) fn read_string_for_scan(path: &Path) -> Result<ScanReadResult, CoreError> {
    const BACKOFF_MS: [u64; 3] = [30, 80, 150];
    let mut attempt = 0usize;
    loop {
        match fs::read_to_string(path) {
            Ok(content) => return Ok(ScanReadResult::Content(content)),
            Err(err) if err.kind() == ErrorKind::NotFound => return Ok(ScanReadResult::NotFound),
            Err(err) if err.kind() == ErrorKind::InvalidData => {
                return Ok(ScanReadResult::InvalidUtf8(err.to_string()));
            }
            Err(err) if is_transient_lock_error(&err) && attempt < BACKOFF_MS.len() => {
                thread::sleep(Duration::from_millis(BACKOFF_MS[attempt]));
                attempt += 1;
            }
            Err(err) => return Err(CoreError::Io(err)),
        }
    }
}

pub(super) fn read_note_file(path: &Path, id: &str) -> Result<String, CoreError> {
    match read_string_for_scan(path)? {
        ScanReadResult::Content(content) => Ok(content),
        ScanReadResult::NotFound => Err(CoreError::NotFound(id.to_string())),
        ScanReadResult::InvalidUtf8(reason) => Err(CoreError::Io(std::io::Error::new(
            ErrorKind::InvalidData,
            reason,
        ))),
    }
}

fn rename_with_retry(old_path: &Path, new_path: &Path) -> std::io::Result<()> {
    let mut last_err = None;
    for attempt in 0..3 {
        match fs::rename(old_path, new_path) {
            Ok(()) => return Ok(()),
            Err(err) if err.kind() == ErrorKind::PermissionDenied && attempt < 2 => {
                last_err = Some(err);
                thread::sleep(Duration::from_millis(20));
            }
            Err(err) => return Err(err),
        }
    }
    Err(last_err.unwrap_or_else(|| {
        std::io::Error::new(ErrorKind::Other, "failed to rename note file")
    }))
}

pub(super) fn normalize_event_file_name(name: &str) -> String {
    name.rsplit(|c| c == '/' || c == '\\')
        .next()
        .unwrap_or(name)
        .to_string()
}

pub(super) fn ensure_writable_dir(dir: &Path) -> Result<(), CoreError> {
    let probe = dir.join(format!(
        ".daynote-write-test-{}.tmp",
        Uuid::new_v4().simple()
    ));
    match fs::write(&probe, b"") {
        Ok(()) => {
            let _ = fs::remove_file(&probe);
            Ok(())
        }
        Err(err) => Err(CoreError::Io(err)),
    }
}

fn extension_for_image_mime(mime_type: &str) -> Option<&'static str> {
    match mime_type.trim().to_ascii_lowercase().as_str() {
        "image/png" => Some("png"),
        "image/jpeg" | "image/jpg" => Some("jpg"),
        "image/webp" => Some("webp"),
        "image/gif" => Some("gif"),
        "image/bmp" => Some("bmp"),
        _ => None,
    }
}

fn mime_for_image_extension(ext: &str) -> Option<&'static str> {
    match ext {
        "png" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        "webp" => Some("image/webp"),
        "gif" => Some("image/gif"),
        "bmp" => Some("image/bmp"),
        "svg" => Some("image/svg+xml"),
        _ => None,
    }
}

fn sanitize_relative_asset_path(raw: &str) -> Option<String> {
    let trimmed = raw.trim().replace('\\', "/");
    let stripped = trimmed.strip_prefix("./").unwrap_or(&trimmed);
    if stripped.is_empty()
        || stripped.starts_with('/')
        || stripped.contains(':')
        || stripped.contains('\0')
    {
        return None;
    }
    let mut clean_parts = Vec::new();
    for part in stripped.split('/') {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." {
            return None;
        }
        clean_parts.push(part);
    }
    if clean_parts.is_empty() {
        return None;
    }
    Some(clean_parts.join("/"))
}
