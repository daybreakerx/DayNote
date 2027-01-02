use std::fs::{self, File};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use tauri::{AppHandle, Manager};
use uuid::Uuid;

use crate::platform;

/// Returns `true` when running a debug build with isolated dev data
/// (unless `DAYNOTE_USE_PROD_DATA` is explicitly set to `1`, `true`, or `TRUE`).
pub fn is_dev_isolated_mode() -> bool {
    if !cfg!(debug_assertions) {
        return false;
    }
    !matches!(
        std::env::var("DAYNOTE_USE_PROD_DATA").ok().as_deref(),
        Some("1" | "true" | "TRUE")
    )
}

/// Returns the non-empty trimmed path from `DAYNOTE_PROFILE_DIR`, if configured.
pub fn env_profile_dir() -> Option<PathBuf> {
    std::env::var("DAYNOTE_PROFILE_DIR")
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

/// Returns `true` once the application has begun its shutdown/exit sequence.
pub fn is_app_exiting(app: &AppHandle) -> bool {
    app.try_state::<crate::sync::SyncManager>()
        .is_some_and(|sync| sync.is_exiting())
}

/// Atomically writes `bytes` to `target` via a unique same-directory hidden temp file,
/// `sync_all()`, and `platform::atomic_replace_file` (with bounded retries on
/// `PermissionDenied` and automatic temp-file cleanup on failure).
pub fn atomic_write_bytes_io(target: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let parent = target.parent().ok_or_else(|| {
        std::io::Error::new(ErrorKind::InvalidInput, "target path has no parent")
    })?;
    if !parent.as_os_str().is_empty() && !parent.is_dir() {
        fs::create_dir_all(parent)?;
    }

    let name = target
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("file");
    let tmp_name = format!(
        ".{name}.{}.tmp",
        &Uuid::new_v4().simple().to_string()[..8]
    );
    let tmp_path = if parent.as_os_str().is_empty() {
        PathBuf::from(tmp_name)
    } else {
        parent.join(tmp_name)
    };

    let write_result = (|| -> std::io::Result<()> {
        let mut file = File::create(&tmp_path)?;
        platform::set_hidden_file_attribute(&tmp_path);
        file.write_all(bytes)?;
        file.sync_all()?;
        Ok(())
    })();
    if let Err(err) = write_result {
        let _ = fs::remove_file(&tmp_path);
        return Err(err);
    }

    let mut last_err = None;
    for attempt in 0..3 {
        match platform::atomic_replace_file(&tmp_path, target) {
            Ok(()) => return Ok(()),
            Err(err) if err.kind() == ErrorKind::PermissionDenied && attempt < 2 => {
                last_err = Some(err);
                thread::sleep(Duration::from_millis(20));
            }
            Err(err) => {
                last_err = Some(err);
                break;
            }
        }
    }

    let _ = fs::remove_file(&tmp_path);
    Err(last_err.unwrap_or_else(|| {
        std::io::Error::new(ErrorKind::Other, "failed to replace temporary file")
    }))
}

pub fn atomic_write_bytes(target: &Path, bytes: &[u8]) -> Result<(), String> {
    atomic_write_bytes_io(target, bytes).map_err(|e| e.to_string())
}

pub fn atomic_write_text(target: &Path, contents: &str) -> Result<(), String> {
    atomic_write_bytes(target, contents.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atomic_write_bytes_and_text_replace_cleanly_without_leftovers() {
        let dir = std::env::temp_dir().join(format!(
            "daynote-runtime-env-test-{}",
            Uuid::new_v4().simple()
        ));
        let target = dir.join("nested").join("config.json");

        atomic_write_text(&target, "{\"v\":1}").expect("initial write");
        assert_eq!(fs::read_to_string(&target).unwrap(), "{\"v\":1}");

        atomic_write_bytes(&target, b"{\"v\":2}").expect("replace write");
        assert_eq!(fs::read_to_string(&target).unwrap(), "{\"v\":2}");

        let entries: Vec<String> = fs::read_dir(target.parent().unwrap())
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().to_string())
            .collect();
        assert_eq!(entries, vec!["config.json".to_string()]);

        let _ = fs::remove_dir_all(&dir);
    }
}
