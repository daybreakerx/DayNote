use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::error::CoreError;
use crate::model::NoteMeta;

pub const META_DIR_NAME: &str = ".daynote";
pub const META_FILE_NAME: &str = "meta.json";
const META_VERSION: u32 = 1;

/// One persisted metadata record in `.daynote/meta.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NoteRecord {
    pub meta: NoteMeta,
    #[serde(alias = "file_name")]
    pub file_name: String,
    #[serde(default, alias = "file_id")]
    pub file_id: Option<String>,
    #[serde(default, alias = "content_hash")]
    pub content_hash: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct MetaFile {
    #[serde(default = "default_version")]
    version: u32,
    #[serde(default, alias = "records", alias = "items")]
    notes: Vec<NoteRecord>,
}

fn default_version() -> u32 {
    META_VERSION
}

fn json_to_io(err: serde_json::Error) -> CoreError {
    CoreError::Io(std::io::Error::new(ErrorKind::InvalidData, err))
}

#[derive(Debug, Clone)]
pub struct MetaStore {
    notes_dir: PathBuf,
}

impl MetaStore {
    pub fn new(notes_dir: &Path) -> Self {
        Self {
            notes_dir: notes_dir.to_path_buf(),
        }
    }

    pub fn meta_dir(&self) -> PathBuf {
        self.notes_dir.join(META_DIR_NAME)
    }

    pub fn meta_path(&self) -> PathBuf {
        self.meta_dir().join(META_FILE_NAME)
    }

    pub fn exists(&self) -> bool {
        self.meta_path().exists()
    }

    /// Loads records from `meta.json`. Missing, empty or corrupt files are treated as an
    /// empty record set so `sync_directory` can recover from the Markdown files on disk.
    pub fn load(&self) -> Result<Vec<NoteRecord>, CoreError> {
        let path = self.meta_path();
        let raw = match fs::read_to_string(&path) {
            Ok(raw) => raw,
            Err(err) if err.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
            Err(err) => return Err(CoreError::Io(err)),
        };
        if raw.trim().is_empty() {
            return Ok(Vec::new());
        }
        if let Ok(file) = serde_json::from_str::<MetaFile>(&raw) {
            return Ok(file.notes);
        }
        if let Ok(list) = serde_json::from_str::<Vec<NoteRecord>>(&raw) {
            return Ok(list);
        }
        Ok(Vec::new())
    }

    /// Atomically persists records via a temporary `.tmp` file and rename.
    pub fn save(&self, records: &[NoteRecord]) -> Result<(), CoreError> {
        let meta_dir = self.meta_dir();
        fs::create_dir_all(&meta_dir)?;
        let file = MetaFile {
            version: META_VERSION,
            notes: records.to_vec(),
        };
        let json = serde_json::to_string_pretty(&file).map_err(json_to_io)?;
        atomic_write(&self.meta_path(), json.as_bytes())
    }
}

/// Atomically writes `bytes` to `target` through a hidden temporary `.tmp` file in the
/// same directory, retrying transient `PermissionDenied` errors on Windows.
pub(crate) fn atomic_write(target: &Path, bytes: &[u8]) -> Result<(), CoreError> {
    let parent = target.parent().ok_or_else(|| {
        CoreError::Io(std::io::Error::new(
            ErrorKind::InvalidInput,
            "target path has no parent directory",
        ))
    })?;
    fs::create_dir_all(parent)?;
    let file_name = target
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("file");
    let nonce = Uuid::new_v4().simple().to_string();
    let tmp_path = parent.join(format!(".{file_name}.{}.tmp", &nonce[..8]));

    if let Err(err) = fs::write(&tmp_path, bytes) {
        let _ = fs::remove_file(&tmp_path);
        return Err(CoreError::Io(err));
    }

    let mut last_err = None;
    for attempt in 0..3 {
        match fs::rename(&tmp_path, target) {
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
    Err(CoreError::Io(last_err.unwrap_or_else(|| {
        std::io::Error::new(ErrorKind::InvalidInput, "failed to rename temporary file")
    })))
}
