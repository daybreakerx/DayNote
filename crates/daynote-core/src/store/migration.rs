use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use crate::error::CoreError;
use crate::file_id::read_file_id;
use crate::markdown::{content_hash, sha256_hex};
use crate::meta_store::{atomic_write, NoteRecord};
use crate::model::DirectorySwitchMode;

use super::groups::normalize_groups;
use super::io::{
    ensure_writable_dir, format_file_name, generate_unique_id, name_conflicts,
    title_from_file_name,
};
use super::NoteStore;

impl NoteStore {
    /// Switches to another notes directory. `SwitchOnly` just opens and syncs the target;
    /// `Migrate` copies notes and UI metadata into the target (resolving filename conflicts
    /// with ` (1)` / ` (2)` suffixes), writes the merged target metadata, and only then
    /// removes the migrated Markdown files from the old directory.
    pub fn migrate_to_dir(
        &self,
        target_dir: PathBuf,
        mode: DirectorySwitchMode,
    ) -> Result<NoteStore, CoreError> {
        fs::create_dir_all(&target_dir)?;
        let source_canonical = fs::canonicalize(&self.notes_dir)?;
        let target_canonical = fs::canonicalize(&target_dir)?;
        if source_canonical == target_canonical {
            return Err(CoreError::Io(std::io::Error::new(
                ErrorKind::InvalidInput,
                "target directory is the same as the current notes directory",
            )));
        }
        ensure_writable_dir(&target_dir)?;

        match mode {
            DirectorySwitchMode::SwitchOnly => {
                let store = NoteStore::new(target_dir)?;
                store.sync_directory()?;
                Ok(store)
            }
            DirectorySwitchMode::Migrate => {
                self.sync_directory()?;
                let source_doc = self.load_document()?;
                let target_store = NoteStore::new(target_dir.clone())?;
                let mut target_doc = target_store.load_document()?;
                let mut used_file_names: Vec<String> = target_doc
                    .notes
                    .iter()
                    .map(|record| record.file_name.clone())
                    .collect();
                let mut used_ids: HashSet<String> = target_doc
                    .notes
                    .iter()
                    .map(|record| record.meta.id.clone())
                    .collect();
                let mut id_remap: HashMap<String, String> = HashMap::new();
                let mut migrated_sources: Vec<PathBuf> = Vec::new();
                let mut migrated_records: Vec<NoteRecord> = Vec::new();
                let asset_renames =
                    migrate_assets_dir(&self.notes_dir, target_store.notes_dir())?;

                for source in &source_doc.notes {
                    let source_path = self.notes_dir.join(&source.file_name);
                    if !source_path.is_file() {
                        continue;
                    }
                    let raw_bytes = fs::read(&source_path)?;
                    let mut content_text = String::from_utf8(raw_bytes).map_err(|err| {
                        CoreError::Io(std::io::Error::new(ErrorKind::InvalidData, err))
                    })?;
                    if !asset_renames.is_empty() {
                        content_text = rewrite_migrated_asset_refs(&content_text, &asset_renames);
                    }
                    let bytes = content_text.as_bytes().to_vec();

                    let base_title = if source.meta.title.is_empty() {
                        title_from_file_name(&source.file_name)
                    } else {
                        source.meta.title.clone()
                    };
                    let mut candidate_title = base_title.clone();
                    let mut suffix = 1u64;
                    loop {
                        let candidate_file_name = format_file_name(&candidate_title);
                        let conflict = used_file_names
                            .iter()
                            .any(|name| name_conflicts(name, &candidate_file_name))
                            || target_dir.join(&candidate_file_name).exists();
                        if !conflict {
                            break;
                        }
                        candidate_title = format!("{base_title} ({suffix})");
                        suffix += 1;
                    }

                    let new_file_name = format_file_name(&candidate_title);
                    let dest_path = target_dir.join(&new_file_name);
                    atomic_write(&dest_path, &bytes)?;
                    let written = fs::read(&dest_path)?;
                    if written != bytes {
                        let _ = fs::remove_file(&dest_path);
                        return Err(CoreError::Io(std::io::Error::new(
                            ErrorKind::InvalidData,
                            "copied note content verification failed",
                        )));
                    }
                    let new_file_id = read_file_id(&dest_path);
                    let mut meta = source.meta.clone();
                    let old_id = meta.id.clone();
                    if used_ids.contains(&meta.id) {
                        meta.id = generate_unique_id(&mut used_ids);
                    } else {
                        used_ids.insert(meta.id.clone());
                    }
                    id_remap.insert(old_id, meta.id.clone());
                    meta.title = candidate_title;
                    migrated_records.push(NoteRecord {
                        meta,
                        file_name: new_file_name.clone(),
                        file_id: new_file_id,
                        content_hash: content_hash(&content_text),
                    });
                    used_file_names.push(new_file_name);
                    migrated_sources.push(source_path);
                }

                let mut used_group_ids: HashSet<String> = target_doc
                    .groups
                    .iter()
                    .map(|group| group.id.clone())
                    .collect();
                for mut group in source_doc.groups {
                    if used_group_ids.contains(&group.id) {
                        group.id = generate_unique_id(&mut used_group_ids);
                    } else {
                        used_group_ids.insert(group.id.clone());
                    }
                    group.note_ids = group
                        .note_ids
                        .into_iter()
                        .filter_map(|id| id_remap.get(&id).cloned())
                        .collect();
                    group.active_note_id = id_remap
                        .get(&group.active_note_id)
                        .cloned()
                        .unwrap_or_default();
                    target_doc.groups.push(group);
                }

                target_doc.notes.extend(migrated_records);
                normalize_groups(&mut target_doc.notes, &mut target_doc.groups);
                target_store.save_document(&target_doc)?;

                for source_path in migrated_sources {
                    if source_path.exists() {
                        match fs::remove_file(&source_path) {
                            Ok(()) => {}
                            Err(err) if err.kind() == ErrorKind::NotFound => {}
                            Err(err) => return Err(CoreError::Io(err)),
                        }
                    }
                }
                Ok(target_store)
            }
        }
    }
}

fn rewrite_migrated_asset_refs(
    content: &str,
    asset_renames: &HashMap<String, String>,
) -> String {
    let mut updated = content.to_string();
    for (old_name, new_name) in asset_renames {
        let old_rel = format!("assets/{old_name}");
        let new_rel = format!("assets/{new_name}");
        updated = updated.replace(&old_rel, &new_rel);
        let old_wiki = format!("![[{old_name}");
        let new_wiki = format!("![[{new_name}");
        updated = updated.replace(&old_wiki, &new_wiki);
    }
    updated
}

fn migrate_assets_dir(
    source_root: &Path,
    target_root: &Path,
) -> Result<HashMap<String, String>, CoreError> {
    let mut renames = HashMap::new();
    let source_assets = source_root.join("assets");
    if !source_assets.is_dir() {
        return Ok(renames);
    }
    let target_assets = target_root.join("assets");
    fs::create_dir_all(&target_assets)?;
    for entry in fs::read_dir(&source_assets)? {
        let Ok(entry) = entry else {
            continue;
        };
        let src_path = entry.path();
        if !src_path.is_file() {
            continue;
        }
        let Some(name_os) = src_path.file_name() else {
            continue;
        };
        let dst_path = target_assets.join(name_os);
        if !dst_path.exists() {
            fs::copy(&src_path, &dst_path)?;
            continue;
        }

        let src_bytes = fs::read(&src_path)?;
        let dst_bytes = fs::read(&dst_path)?;
        if src_bytes == dst_bytes {
            continue;
        }

        let old_name = name_os.to_string_lossy().to_string();
        let short_hash = &sha256_hex(&src_bytes)[..8];
        let stem = src_path
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| old_name.clone());
        let ext = src_path
            .extension()
            .map(|e| format!(".{}", e.to_string_lossy()))
            .unwrap_or_default();

        let mut candidate = format!("{stem}-{short_hash}{ext}");
        let mut suffix = 1u32;
        loop {
            let candidate_path = target_assets.join(&candidate);
            if !candidate_path.exists() {
                fs::write(&candidate_path, &src_bytes)?;
                renames.insert(old_name, candidate);
                break;
            }
            if fs::read(&candidate_path).ok().as_deref() == Some(src_bytes.as_slice()) {
                renames.insert(old_name, candidate);
                break;
            }
            candidate = format!("{stem}-{short_hash}-{suffix}{ext}");
            suffix += 1;
        }
    }
    Ok(renames)
}
