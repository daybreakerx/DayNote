use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::ErrorKind;

use crate::error::CoreError;
use crate::file_id::read_file_id;
use crate::markdown::{content_hash, extract_legacy_daynote_frontmatter};
use crate::meta_store::{atomic_write, MetaDocument, NoteRecord};
use crate::model::{Note, NoteMeta};

use super::groups::normalize_groups;
use super::io::{
    find_record_index, format_file_name, generate_unique_id, is_valid_note_id, name_conflicts,
    normalize_event_file_name, normalize_record, read_note_file, read_string_for_scan,
    title_from_file_name, update_record_file_id, validate_note_id, ScanReadResult,
};
use super::{DiskFile, NoteStore, SyncReport, UnreadableFile};

impl NoteStore {
    fn scan_disk(&self) -> Result<(Vec<DiskFile>, Vec<UnreadableFile>), CoreError> {
        fs::create_dir_all(&self.notes_dir)?;
        let mut files = Vec::new();
        let mut unreadable = Vec::new();
        for entry in fs::read_dir(&self.notes_dir)? {
            let entry = match entry {
                Ok(entry) => entry,
                Err(err) if err.kind() == ErrorKind::NotFound => continue,
                Err(err) => return Err(CoreError::Io(err)),
            };
            let file_name_os = entry.file_name();
            let Some(file_name) = file_name_os.to_str() else {
                continue;
            };
            if file_name.starts_with('.') {
                continue;
            }
            let Some(title) = file_name.strip_suffix(".md") else {
                continue;
            };
            if title.is_empty() {
                continue;
            }
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let raw_content = match read_string_for_scan(&path)? {
                ScanReadResult::Content(content) => content,
                ScanReadResult::NotFound => continue,
                ScanReadResult::InvalidUtf8(reason) => {
                    unreadable.push(UnreadableFile {
                        file_name: file_name.to_string(),
                        reason,
                    });
                    continue;
                }
            };
            let file_id = read_file_id(&path);
            let content_hash = content_hash(&raw_content);
            files.push(DiskFile {
                file_name: file_name.to_string(),
                title: title.to_string(),
                path,
                file_id,
                raw_content,
                content_hash,
            });
        }
        files.sort_by(|a, b| a.file_name.cmp(&b.file_name));
        unreadable.sort_by(|a, b| a.file_name.cmp(&b.file_name));
        Ok((files, unreadable))
    }

    /// Scans top-level `*.md` files and reconciles them with `.daynote/meta.json`.
    ///
    /// Matching order:
    /// 1. exact `file_name` match (updates `file_id`/`content_hash`, keeps UI state);
    /// 2. remaining orphans vs untracked files by OS `file_id`;
    /// 3. remaining orphans vs untracked files by unique non-empty `content_hash`;
    /// 4. untracked files become legacy-migrated notes or brand-new plain notes;
    /// 5. unmatched orphan records are removed (preserving tracked non-UTF-8 files).
    pub fn sync_directory(&self) -> Result<SyncReport, CoreError> {
        fs::create_dir_all(&self.notes_dir)?;
        let meta_store = self.meta_store();
        let meta_existed = meta_store.exists();
        let doc = meta_store.load_document()?;
        let mut records = doc.notes;
        let mut groups = doc.groups;
        let mut dirty = !meta_existed;
        for record in &mut records {
            if normalize_record(record) {
                dirty = true;
            }
        }

        let (disk_files, unreadable_files) = self.scan_disk()?;
        let mut report = SyncReport {
            unreadable_files,
            ..Default::default()
        };
        let mut disk_matched = vec![false; disk_files.len()];
        let mut record_matched = vec![false; records.len()];

        // 0. Preserve tracked records whose backing file is currently unreadable (non-UTF-8).
        for (rec_idx, record) in records.iter().enumerate() {
            let is_unreadable = report.unreadable_files.iter().any(|u| {
                u.file_name == record.file_name || name_conflicts(&u.file_name, &record.file_name)
            });
            if is_unreadable {
                record_matched[rec_idx] = true;
                report.unreadable_note_ids.insert(record.meta.id.clone());
            }
        }

        // 1. Exact file_name matches.
        for (rec_idx, record) in records.iter_mut().enumerate() {
            if record_matched[rec_idx] {
                continue;
            }
            let mut found_disk = None;
            for (disk_idx, disk) in disk_files.iter().enumerate() {
                if !disk_matched[disk_idx] && disk.file_name == record.file_name {
                    found_disk = Some(disk_idx);
                    break;
                }
            }
            let Some(disk_idx) = found_disk else {
                continue;
            };
            disk_matched[disk_idx] = true;
            record_matched[rec_idx] = true;
            let disk = &disk_files[disk_idx];
            if record.content_hash != disk.content_hash {
                record.content_hash = disk.content_hash.clone();
                report.content_changed.push(record.meta.id.clone());
                dirty = true;
            }
            if update_record_file_id(record, &disk.file_id) {
                dirty = true;
            }
            if record.meta.title != disk.title {
                record.meta.title = disk.title.clone();
                dirty = true;
            }
        }

        // 2a. Rename tracking by exact OS file_id.
        for rec_idx in 0..records.len() {
            if record_matched[rec_idx] {
                continue;
            }
            let Some(fid) = records[rec_idx]
                .file_id
                .clone()
                .filter(|id| !id.is_empty())
            else {
                continue;
            };
            let mut found_disk = None;
            for (disk_idx, disk) in disk_files.iter().enumerate() {
                if !disk_matched[disk_idx] && disk.file_id.as_deref() == Some(fid.as_str()) {
                    found_disk = Some(disk_idx);
                    break;
                }
            }
            let Some(disk_idx) = found_disk else {
                continue;
            };
            disk_matched[disk_idx] = true;
            record_matched[rec_idx] = true;
            let disk = &disk_files[disk_idx];
            let old_hash = records[rec_idx].content_hash.clone();
            records[rec_idx].file_name = disk.file_name.clone();
            records[rec_idx].meta.title = disk.title.clone();
            records[rec_idx].file_id = disk.file_id.clone();
            records[rec_idx].content_hash = disk.content_hash.clone();
            if old_hash != disk.content_hash {
                report
                    .content_changed
                    .push(records[rec_idx].meta.id.clone());
            }
            report
                .renamed
                .push((records[rec_idx].meta.id.clone(), disk.title.clone()));
            dirty = true;
        }

        // 2b. Rename tracking by unique non-empty content hash.
        let empty_hash = content_hash("");
        let mut orphan_hash_counts: HashMap<String, usize> = HashMap::new();
        for (rec_idx, record) in records.iter().enumerate() {
            if record_matched[rec_idx] {
                continue;
            }
            if record.content_hash.is_empty() || record.content_hash == empty_hash {
                continue;
            }
            *orphan_hash_counts
                .entry(record.content_hash.clone())
                .or_insert(0) += 1;
        }
        let mut disk_hash_counts: HashMap<String, usize> = HashMap::new();
        for (disk_idx, disk) in disk_files.iter().enumerate() {
            if disk_matched[disk_idx] {
                continue;
            }
            if disk.raw_content.is_empty()
                || disk.content_hash.is_empty()
                || disk.content_hash == empty_hash
            {
                continue;
            }
            *disk_hash_counts
                .entry(disk.content_hash.clone())
                .or_insert(0) += 1;
        }
        for rec_idx in 0..records.len() {
            if record_matched[rec_idx] {
                continue;
            }
            let hash = records[rec_idx].content_hash.clone();
            if hash.is_empty() || hash == empty_hash {
                continue;
            }
            if orphan_hash_counts.get(&hash).copied().unwrap_or(0) != 1 {
                continue;
            }
            if disk_hash_counts.get(&hash).copied().unwrap_or(0) != 1 {
                continue;
            }
            let mut found_disk = None;
            for (disk_idx, disk) in disk_files.iter().enumerate() {
                if !disk_matched[disk_idx] && disk.content_hash == hash {
                    found_disk = Some(disk_idx);
                    break;
                }
            }
            let Some(disk_idx) = found_disk else {
                continue;
            };
            disk_matched[disk_idx] = true;
            record_matched[rec_idx] = true;
            let disk = &disk_files[disk_idx];
            records[rec_idx].file_name = disk.file_name.clone();
            records[rec_idx].meta.title = disk.title.clone();
            records[rec_idx].file_id = disk.file_id.clone();
            records[rec_idx].content_hash = disk.content_hash.clone();
            report
                .renamed
                .push((records[rec_idx].meta.id.clone(), disk.title.clone()));
            dirty = true;
        }

        // 3. Remaining untracked files: migrate legacy DayNote files or register new ones.
        let mut used_ids: HashSet<String> = records.iter().map(|r| r.meta.id.clone()).collect();
        let mut added_records: Vec<NoteRecord> = Vec::new();
        for disk_idx in 0..disk_files.len() {
            if disk_matched[disk_idx] {
                continue;
            }
            let disk = &disk_files[disk_idx];
            let title = disk.title.clone();
            if let Some((legacy, cleaned)) =
                extract_legacy_daynote_frontmatter(&disk.raw_content)
            {
                let id = legacy
                    .id
                    .as_deref()
                    .filter(|id| !id.is_empty() && is_valid_note_id(id) && !used_ids.contains(*id))
                    .map(|id| id.to_string())
                    .unwrap_or_else(|| generate_unique_id(&mut used_ids));
                used_ids.insert(id.clone());
                let mut meta = NoteMeta::new_with_title(id.clone(), title.clone());
                legacy.apply_ui_to_meta(&mut meta);
                meta.title = title;
                meta.id = id.clone();

                atomic_write(&disk.path, cleaned.as_bytes())?;
                let new_file_id = read_file_id(&disk.path);
                let new_hash = content_hash(&cleaned);
                added_records.push(NoteRecord {
                    meta,
                    file_name: disk.file_name.clone(),
                    file_id: new_file_id,
                    content_hash: new_hash,
                });
                report.added.push(id);
            } else {
                let id = generate_unique_id(&mut used_ids);
                let meta = NoteMeta::new_with_title(id.clone(), title);
                added_records.push(NoteRecord {
                    meta,
                    file_name: disk.file_name.clone(),
                    file_id: disk.file_id.clone(),
                    content_hash: disk.content_hash.clone(),
                });
                report.added.push(id);
            }
            dirty = true;
        }

        // 4. Drop unmatched orphan records and append newly tracked records.
        let mut final_records =
            Vec::with_capacity(records.len() + added_records.len());
        for (rec_idx, record) in records.into_iter().enumerate() {
            if record_matched[rec_idx] {
                final_records.push(record);
            } else {
                report.removed.push(record.meta.id.clone());
                dirty = true;
            }
        }
        final_records.extend(added_records);

        if normalize_groups(&mut final_records, &mut groups) {
            dirty = true;
        }

        if dirty {
            meta_store.save_document(&MetaDocument {
                notes: final_records,
                groups,
            })?;
        }
        if let Ok(mut diag) = self.diagnostics.lock() {
            diag.unreadable_files = report.unreadable_files.clone();
            diag.unreadable_note_ids = report.unreadable_note_ids.clone();
        }
        Ok(report)
    }

    /// Handles an explicit OS rename event for a tracked Markdown file, immediately
    /// updating `file_name`, `meta.title` and `file_id` in `.daynote/meta.json`.
    pub fn handle_external_rename(
        &self,
        old_file_name: &str,
        new_file_name: &str,
    ) -> Result<Option<Note>, CoreError> {
        fs::create_dir_all(&self.notes_dir)?;
        let old_raw = normalize_event_file_name(old_file_name);
        let new_raw = normalize_event_file_name(new_file_name);
        if old_raw.is_empty() || new_raw.is_empty() {
            return Ok(None);
        }
        let old_candidates = if old_raw.ends_with(".md") {
            vec![old_raw.clone()]
        } else {
            vec![old_raw.clone(), format_file_name(&old_raw)]
        };
        let new_name = if new_raw.ends_with(".md") {
            new_raw
        } else if self.notes_dir.join(&new_raw).exists() {
            new_raw
        } else {
            format_file_name(&new_raw)
        };

        let meta_store = self.meta_store();
        let mut doc = meta_store.load_document()?;
        for record in &mut doc.notes {
            normalize_record(record);
        }

        let Some(pos) = doc.notes.iter().position(|record| {
            old_candidates
                .iter()
                .any(|candidate| candidate == &record.file_name)
        }) else {
            // The event may race with (or arrive after) a directory sync.
            let _ = self.sync_directory()?;
            let synced = self.load_document()?.notes;
            let new_candidates = if new_name.ends_with(".md") {
                vec![new_name.clone()]
            } else {
                vec![new_name.clone(), format_file_name(&new_name)]
            };
            let Some(record) = synced
                .iter()
                .find(|record| new_candidates.iter().any(|c| c == &record.file_name))
            else {
                return Ok(None);
            };
            let content =
                read_note_file(&self.notes_dir.join(&record.file_name), &record.meta.id)?;
            return Ok(Some(Note {
                meta: record.meta.clone(),
                content,
            }));
        };

        let new_title = title_from_file_name(&new_name);
        if doc
            .notes
            .iter()
            .enumerate()
            .any(|(idx, record)| idx != pos && name_conflicts(&record.file_name, &new_name))
        {
            return Err(CoreError::DuplicateTitle(new_title));
        }

        let target_path = self.notes_dir.join(&new_name);
        doc.notes[pos].file_name = new_name.clone();
        doc.notes[pos].meta.title = new_title;
        if target_path.exists() {
            doc.notes[pos].file_id = read_file_id(&target_path);
        } else {
            doc.notes[pos].file_id = None;
        }
        let meta = doc.notes[pos].meta.clone();
        meta_store.save_document(&doc)?;

        match fs::read_to_string(&target_path) {
            Ok(content) => Ok(Some(Note { meta, content })),
            Err(err) if err.kind() == ErrorKind::NotFound => Ok(None),
            Err(err) => Err(CoreError::Io(err)),
        }
    }

    pub fn list_notes(&self) -> Result<Vec<Note>, CoreError> {
        self.sync_directory()?;
        let records = self.load_document()?.notes;
        let mut notes = Vec::with_capacity(records.len());
        for record in records {
            let path = self.notes_dir.join(&record.file_name);
            let Ok(content) = fs::read_to_string(&path) else {
                continue;
            };
            notes.push(Note {
                meta: record.meta,
                content,
            });
        }
        notes.sort_by(|a, b| b.meta.updated_at.cmp(&a.meta.updated_at));
        Ok(notes)
    }

    /// Strict variant of `list_notes` for cloud sync:
    /// - Known non-UTF-8 files are skipped and reported in the returned `HashSet<String>`.
    /// - Any other read failure (such as a Windows sharing lock) aborts with `Err` so sync
    ///   never mistakes an unreadable file for a deleted note.
    pub fn list_notes_strict(&self) -> Result<(Vec<Note>, HashSet<String>), CoreError> {
        let report = self.sync_directory()?;
        let mut unreadable_ids = report.unreadable_note_ids;
        let records = self.load_document()?.notes;
        let mut notes = Vec::with_capacity(records.len());
        for record in records {
            if unreadable_ids.contains(&record.meta.id) {
                continue;
            }
            let path = self.notes_dir.join(&record.file_name);
            match read_string_for_scan(&path)? {
                ScanReadResult::Content(content) => {
                    notes.push(Note {
                        meta: record.meta,
                        content,
                    });
                }
                ScanReadResult::NotFound => continue,
                ScanReadResult::InvalidUtf8(_) => {
                    unreadable_ids.insert(record.meta.id);
                    continue;
                }
            }
        }
        notes.sort_by(|a, b| b.meta.updated_at.cmp(&a.meta.updated_at));
        Ok((notes, unreadable_ids))
    }

    pub fn get_note(&self, id: &str) -> Result<Note, CoreError> {
        validate_note_id(id)?;
        self.sync_directory()?;
        let records = self.load_document()?.notes;
        let pos = find_record_index(&records, id)?;
        let record = &records[pos];
        let content = read_note_file(&self.notes_dir.join(&record.file_name), id)?;
        Ok(Note {
            meta: record.meta.clone(),
            content,
        })
    }
}
