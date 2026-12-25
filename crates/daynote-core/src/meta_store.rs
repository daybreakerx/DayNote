use std::fs::{self, File};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::error::CoreError;
use crate::model::{NoteMeta, TabGroupMeta};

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

/// Complete persisted metadata document in `.daynote/meta.json`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MetaDocument {
    #[serde(default)]
    pub notes: Vec<NoteRecord>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<TabGroupMeta>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct MetaFile {
    #[serde(default = "default_version")]
    version: u32,
    #[serde(default, alias = "records", alias = "items")]
    notes: Vec<NoteRecord>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    groups: Vec<TabGroupMeta>,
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

    /// Loads the complete metadata document (`notes` and `groups`) from `meta.json`.
    /// Missing, empty, or corrupt files return an empty document so `sync_directory`
    /// can recover from the Markdown files on disk.
    pub fn load_document(&self) -> Result<MetaDocument, CoreError> {
        let path = self.meta_path();
        let raw = match fs::read_to_string(&path) {
            Ok(raw) => raw,
            Err(err) if err.kind() == ErrorKind::NotFound => return Ok(MetaDocument::default()),
            Err(err) => return Err(CoreError::Io(err)),
        };
        if raw.trim().is_empty() {
            return Ok(MetaDocument::default());
        }
        if let Ok(file) = serde_json::from_str::<MetaFile>(&raw) {
            return Ok(MetaDocument {
                notes: file.notes,
                groups: file.groups,
            });
        }
        if let Ok(list) = serde_json::from_str::<Vec<NoteRecord>>(&raw) {
            return Ok(MetaDocument {
                notes: list,
                groups: Vec::new(),
            });
        }
        backup_corrupt_file(&path);
        Ok(MetaDocument::default())
    }

    /// Atomically persists the complete metadata document (`notes` and `groups`) via a
    /// temporary `.tmp` file and rename.
    pub fn save_document(&self, doc: &MetaDocument) -> Result<(), CoreError> {
        let meta_dir = self.meta_dir();
        fs::create_dir_all(&meta_dir)?;
        let file = MetaFile {
            version: META_VERSION,
            notes: doc.notes.clone(),
            groups: doc.groups.clone(),
        };
        let json = serde_json::to_string_pretty(&file).map_err(json_to_io)?;
        atomic_write(&self.meta_path(), json.as_bytes())
    }

    /// Loads records from `meta.json`. Missing, empty or corrupt files are treated as an
    /// empty record set so `sync_directory` can recover from the Markdown files on disk.
    pub fn load(&self) -> Result<Vec<NoteRecord>, CoreError> {
        Ok(self.load_document()?.notes)
    }

    /// Atomically persists records via a temporary `.tmp` file and rename.
    pub fn save(&self, records: &[NoteRecord]) -> Result<(), CoreError> {
        self.save_document(&MetaDocument {
            notes: records.to_vec(),
            groups: Vec::new(),
        })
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

    let write_result = (|| -> std::io::Result<()> {
        let mut file = File::create(&tmp_path)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        Ok(())
    })();
    if let Err(err) = write_result {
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

/// Preserves an unparseable metadata file as `<name>.corrupt` before falling back to
/// recovery so user data is never silently overwritten.
fn backup_corrupt_file(path: &Path) {
    let Some(file_name) = path.file_name().and_then(|n| n.to_str()) else {
        return;
    };
    let backup_path = path.with_file_name(format!("{file_name}.corrupt"));
    if fs::rename(path, &backup_path).is_err() {
        let _ = fs::copy(path, &backup_path);
    }
}
