use std::collections::HashSet;
use std::io::ErrorKind;

use chrono::Utc;

use crate::error::CoreError;
use crate::meta_store::NoteRecord;
use crate::model::{DetachTabOutcome, DockEdge, Note, NoteMeta, TabGroupMeta, TabGroupPatch};

use super::io::{
    find_group_index, find_record_index, generate_unique_id, read_note_file, validate_note_id,
};
use super::NoteStore;

impl NoteStore {
    pub fn list_tab_groups(&self) -> Result<Vec<TabGroupMeta>, CoreError> {
        self.sync_directory()?;
        Ok(self.load_document()?.groups)
    }

    pub fn get_tab_group(&self, group_id: &str) -> Result<TabGroupMeta, CoreError> {
        validate_note_id(group_id)?;
        self.sync_directory()?;
        let doc = self.load_document()?;
        let pos = find_group_index(&doc.groups, group_id)?;
        Ok(doc.groups[pos].clone())
    }

    pub fn find_group_for_note(&self, note_id: &str) -> Result<Option<TabGroupMeta>, CoreError> {
        validate_note_id(note_id)?;
        self.sync_directory()?;
        let doc = self.load_document()?;
        Ok(doc
            .groups
            .into_iter()
            .find(|group| group.note_ids.iter().any(|id| id == note_id)))
    }

    pub fn merge_into_group(
        &self,
        target_note_or_group_id: &str,
        source_note_ids: &[String],
        activate_note_id: Option<&str>,
    ) -> Result<TabGroupMeta, CoreError> {
        self.merge_into_group_with_slots(
            target_note_or_group_id,
            source_note_ids,
            activate_note_id,
            None,
        )
    }

    pub fn merge_into_group_with_slots(
        &self,
        target_note_or_group_id: &str,
        source_note_ids: &[String],
        activate_note_id: Option<&str>,
        visible_slots: Option<usize>,
    ) -> Result<TabGroupMeta, CoreError> {
        validate_note_id(target_note_or_group_id)?;
        for src_id in source_note_ids {
            validate_note_id(src_id)?;
        }
        if let Some(active_id) = activate_note_id {
            validate_note_id(active_id)?;
        }

        self.sync_directory()?;
        let mut doc = self.load_document()?;

        // Verify all source notes exist.
        for src_id in source_note_ids {
            find_record_index(&doc.notes, src_id)?;
        }

        // Resolve target: existing group id, note inside an existing group, or standalone note.
        let now = Utc::now();
        let target_group_id = if let Some(group) = doc
            .groups
            .iter()
            .find(|g| g.id == target_note_or_group_id)
        {
            group.id.clone()
        } else if let Some(group) = doc
            .groups
            .iter()
            .find(|g| g.note_ids.iter().any(|id| id == target_note_or_group_id))
        {
            group.id.clone()
        } else {
            let note_pos = find_record_index(&doc.notes, target_note_or_group_id)?;
            let target_meta = doc.notes[note_pos].meta.clone();
            let mut used_group_ids: HashSet<String> =
                doc.groups.iter().map(|g| g.id.clone()).collect();
            let new_group_id = generate_unique_id(&mut used_group_ids);
            doc.groups.push(TabGroupMeta {
                id: new_group_id.clone(),
                note_ids: vec![target_meta.id.clone()],
                active_note_id: target_meta.id.clone(),
                x: target_meta.x,
                y: target_meta.y,
                width: target_meta.width,
                height: target_meta.height,
                pinned: target_meta.pinned,
                collapsed: target_meta.collapsed,
                visible: target_meta.visible,
                dock_edge: target_meta.dock_edge,
                created_at: now,
                updated_at: now,
            });
            new_group_id
        };

        // Collect deduplicated source note ids that are not already in target group.
        let target_pos = find_group_index(&doc.groups, &target_group_id)?;
        let mut seen: HashSet<String> = doc.groups[target_pos].note_ids.iter().cloned().collect();
        let mut to_append: Vec<String> = Vec::new();
        for src_id in source_note_ids {
            if seen.insert(src_id.clone()) {
                to_append.push(src_id.clone());
            }
        }

        if doc.groups[target_pos].note_ids.len() + to_append.len() < 2 {
            return Err(CoreError::Io(std::io::Error::new(
                ErrorKind::InvalidInput,
                "tab group requires at least 2 distinct notes",
            )));
        }

        // Remove moved notes from any other groups they previously belonged to.
        let moved_set: HashSet<&str> = to_append.iter().map(String::as_str).collect();
        for group in &mut doc.groups {
            if group.id == target_group_id {
                continue;
            }
            group
                .note_ids
                .retain(|id| !moved_set.contains(id.as_str()));
        }

        // Append new source notes to target group and apply optional activation.
        let target_group = &mut doc.groups[target_pos];
        target_group.note_ids.extend(to_append);
        if let Some(active_id) = activate_note_id {
            if !target_group.note_ids.iter().any(|id| id == active_id) {
                return Err(CoreError::NotFound(active_id.to_string()));
            }
            let prev_active = target_group.active_note_id.clone();
            if let Some(slots) = visible_slots {
                promote_tab_into_visible_slots(
                    &mut target_group.note_ids,
                    &prev_active,
                    active_id,
                    slots,
                );
            }
            target_group.active_note_id = active_id.to_string();
        }
        target_group.updated_at = now;

        normalize_groups(&mut doc.notes, &mut doc.groups);
        self.save_document(&doc)?;

        let final_pos = find_group_index(&doc.groups, &target_group_id)?;
        Ok(doc.groups[final_pos].clone())
    }

    pub fn activate_group_tab(
        &self,
        group_id: &str,
        note_id: &str,
    ) -> Result<TabGroupMeta, CoreError> {
        self.activate_group_tab_with_slots(group_id, note_id, None)
    }

    pub fn activate_group_tab_with_slots(
        &self,
        group_id: &str,
        note_id: &str,
        visible_slots: Option<usize>,
    ) -> Result<TabGroupMeta, CoreError> {
        validate_note_id(group_id)?;
        validate_note_id(note_id)?;
        self.sync_directory()?;
        let mut doc = self.load_document()?;
        let pos = find_group_index(&doc.groups, group_id)?;
        if !doc.groups[pos].note_ids.iter().any(|id| id == note_id) {
            return Err(CoreError::NotFound(note_id.to_string()));
        }
        let prev_active = doc.groups[pos].active_note_id.clone();
        if let Some(slots) = visible_slots {
            promote_tab_into_visible_slots(
                &mut doc.groups[pos].note_ids,
                &prev_active,
                note_id,
                slots,
            );
        }
        doc.groups[pos].active_note_id = note_id.to_string();
        doc.groups[pos].updated_at = Utc::now();
        let updated = doc.groups[pos].clone();
        self.save_document(&doc)?;
        Ok(updated)
    }

    pub fn reorder_group_tabs(
        &self,
        group_id: &str,
        ordered_note_ids: &[String],
    ) -> Result<TabGroupMeta, CoreError> {
        validate_note_id(group_id)?;
        self.sync_directory()?;
        let mut doc = self.load_document()?;
        let pos = find_group_index(&doc.groups, group_id)?;
        let existing_set: HashSet<&str> = doc.groups[pos]
            .note_ids
            .iter()
            .map(String::as_str)
            .collect();
        let incoming_set: HashSet<&str> = ordered_note_ids.iter().map(String::as_str).collect();
        if ordered_note_ids.len() != doc.groups[pos].note_ids.len()
            || incoming_set.len() != ordered_note_ids.len()
            || incoming_set != existing_set
        {
            return Err(CoreError::Io(std::io::Error::new(
                ErrorKind::InvalidInput,
                "ordered_note_ids must contain the exact same set of note ids",
            )));
        }

        doc.groups[pos].note_ids = ordered_note_ids.to_vec();
        let active_pos = doc.groups[pos]
            .note_ids
            .iter()
            .position(|id| id == &doc.groups[pos].active_note_id);
        if active_pos.is_none() {
            doc.groups[pos].active_note_id = doc.groups[pos].note_ids[0].clone();
        }
        doc.groups[pos].updated_at = Utc::now();
        let updated = doc.groups[pos].clone();
        self.save_document(&doc)?;
        Ok(updated)
    }

    pub fn detach_note_from_group(
        &self,
        group_id: &str,
        note_id: &str,
        new_x: Option<f64>,
        new_y: Option<f64>,
        visible: bool,
    ) -> Result<DetachTabOutcome, CoreError> {
        validate_note_id(group_id)?;
        validate_note_id(note_id)?;
        self.sync_directory()?;
        let mut doc = self.load_document()?;
        let group_pos = find_group_index(&doc.groups, group_id)?;
        let Some(tab_pos) = doc.groups[group_pos]
            .note_ids
            .iter()
            .position(|id| id == note_id)
        else {
            return Err(CoreError::NotFound(note_id.to_string()));
        };

        let group_x = doc.groups[group_pos].x;
        let group_y = doc.groups[group_pos].y;
        let now = Utc::now();

        doc.groups[group_pos].note_ids.remove(tab_pos);

        // Update detached note metadata.
        let detached_rec_pos = find_record_index(&doc.notes, note_id)?;
        {
            let meta = &mut doc.notes[detached_rec_pos].meta;
            meta.x = new_x.unwrap_or(group_x + 24.0);
            meta.y = new_y.unwrap_or(group_y + 24.0);
            meta.visible = visible;
            meta.dock_edge = None;
            meta.collapsed = false;
            meta.updated_at = now;
        }

        let dissolved_note_id = match doc.groups[group_pos].note_ids.len() {
            0 => {
                doc.groups.remove(group_pos);
                None
            }
            1 => {
                let group = doc.groups.remove(group_pos);
                let remaining_id = group.note_ids[0].clone();
                if let Some(rec) = doc.notes.iter_mut().find(|r| r.meta.id == remaining_id) {
                    apply_group_state_to_note(&group, &mut rec.meta);
                    rec.meta.updated_at = now;
                }
                Some(remaining_id)
            }
            _ => {
                let group = &mut doc.groups[group_pos];
                if group.active_note_id == note_id
                    || !group.note_ids.iter().any(|id| id == &group.active_note_id)
                {
                    group.active_note_id = group.note_ids[0].clone();
                }
                group.updated_at = now;
                None
            }
        };

        normalize_groups(&mut doc.notes, &mut doc.groups);
        self.save_document(&doc)?;

        let detached_rec = &doc.notes[find_record_index(&doc.notes, note_id)?];
        let detached_content = read_note_file(
            &self.notes_dir.join(&detached_rec.file_name),
            &detached_rec.meta.id,
        )?;
        let detached_note = Note {
            meta: detached_rec.meta.clone(),
            content: detached_content,
        };

        let dissolved_note = match dissolved_note_id {
            Some(rem_id) => {
                let rem_rec = &doc.notes[find_record_index(&doc.notes, &rem_id)?];
                let rem_content = read_note_file(
                    &self.notes_dir.join(&rem_rec.file_name),
                    &rem_rec.meta.id,
                )?;
                Some(Note {
                    meta: rem_rec.meta.clone(),
                    content: rem_content,
                })
            }
            None => None,
        };

        let remaining_group = doc
            .groups
            .iter()
            .find(|g| g.id == group_id)
            .cloned();

        Ok(DetachTabOutcome {
            detached_note,
            remaining_group,
            dissolved_note,
        })
    }

    pub fn patch_tab_group(
        &self,
        group_id: &str,
        patch: TabGroupPatch,
    ) -> Result<TabGroupMeta, CoreError> {
        validate_note_id(group_id)?;
        let (mut doc, pos) = self.load_document_for_group(group_id)?;

        {
            let group = &mut doc.groups[pos];
            if let Some(x) = patch.x {
                group.x = x;
            }
            if let Some(y) = patch.y {
                group.y = y;
            }
            if let Some(width) = patch.width {
                group.width = width;
            }
            if let Some(height) = patch.height {
                group.height = height;
            }
            if let Some(pinned) = patch.pinned {
                group.pinned = pinned;
            }
            if let Some(collapsed) = patch.collapsed {
                group.collapsed = collapsed;
            }
            if let Some(visible) = patch.visible {
                group.visible = visible;
            }
            if let Some(dock_edge) = patch.dock_edge {
                group.dock_edge = dock_edge;
            }
            if let Some(active_note_id) = patch.active_note_id {
                if !group.note_ids.iter().any(|id| id == &active_note_id) {
                    return Err(CoreError::NotFound(active_note_id));
                }
                group.active_note_id = active_note_id;
            }
            group.updated_at = Utc::now();
        }

        normalize_groups(&mut doc.notes, &mut doc.groups);
        self.save_document(&doc)?;
        let final_pos = find_group_index(&doc.groups, group_id)?;
        Ok(doc.groups[final_pos].clone())
    }

    pub fn set_tab_group_geometry(
        &self,
        group_id: &str,
        x: f64,
        y: f64,
        width: f64,
        height: f64,
    ) -> Result<TabGroupMeta, CoreError> {
        self.patch_tab_group(
            group_id,
            TabGroupPatch {
                x: Some(x),
                y: Some(y),
                width: Some(width),
                height: Some(height),
                ..Default::default()
            },
        )
    }

    pub fn set_tab_group_dock_edge(
        &self,
        group_id: &str,
        edge: Option<DockEdge>,
    ) -> Result<TabGroupMeta, CoreError> {
        self.patch_tab_group(
            group_id,
            TabGroupPatch {
                dock_edge: Some(edge),
                ..Default::default()
            },
        )
    }
}

fn apply_group_state_to_note(group: &TabGroupMeta, meta: &mut NoteMeta) {
    meta.x = group.x;
    meta.y = group.y;
    meta.width = group.width;
    meta.height = group.height;
    meta.pinned = group.pinned;
    meta.collapsed = group.collapsed;
    meta.visible = group.visible;
    meta.dock_edge = group.dock_edge;
}

/// Ensures `target_id` sits within the visible tab slots (`0..visible_slots`).
///
/// - If `target_id` is already inside the visible region, order is kept unchanged.
/// - If `target_id` is in the overflow region (`>= slots`), it moves into the last
///   visible slot (`slots - 1`); when `current_active` occupies that slot, it keeps
///   the previously active tab visible right beside the newly selected tab.
pub fn promote_tab_into_visible_slots(
    note_ids: &mut Vec<String>,
    current_active: &str,
    target_id: &str,
    visible_slots: usize,
) {
    let slots = visible_slots.max(1);
    let Some(pos) = note_ids.iter().position(|id| id == target_id) else {
        return;
    };
    if slots >= note_ids.len() || pos < slots {
        return;
    }
    let target = note_ids.remove(pos);
    if slots == 1 {
        note_ids.insert(0, target);
        return;
    }
    let last_slot = slots - 1;
    if note_ids.get(last_slot).map(String::as_str) == Some(current_active) {
        let displaced = note_ids.remove(last_slot - 1);
        note_ids.insert(last_slot - 1, target);
        note_ids.insert(slots, displaced);
    } else {
        note_ids.insert(last_slot, target);
    }
}

/// Backwards-compatible wrapper around `promote_tab_into_visible_slots` for the
/// legacy two-slot layout.
pub fn promote_tab_into_top_two(
    note_ids: &mut Vec<String>,
    current_active: &str,
    target_id: &str,
) {
    promote_tab_into_visible_slots(note_ids, current_active, target_id, 2);
}

/// Enforces all tab-group invariants against `records`, dissolving 1-note groups
/// back into standalone notes and mirroring `visible`/`dock_edge` onto members.
pub fn normalize_groups(records: &mut [NoteRecord], groups: &mut Vec<TabGroupMeta>) -> bool {
    let mut changed = false;
    let existing_ids: HashSet<String> = records.iter().map(|r| r.meta.id.clone()).collect();
    let mut claimed_note_ids: HashSet<String> = HashSet::new();
    let mut seen_group_ids: HashSet<String> = HashSet::new();
    let mut kept_groups: Vec<TabGroupMeta> = Vec::with_capacity(groups.len());

    for mut group in groups.drain(..) {
        let orig_note_ids = group.note_ids.clone();
        let mut deduped = Vec::with_capacity(group.note_ids.len());
        for note_id in &group.note_ids {
            if existing_ids.contains(note_id) && claimed_note_ids.insert(note_id.clone()) {
                deduped.push(note_id.clone());
            }
        }
        if deduped != orig_note_ids {
            group.note_ids = deduped;
            changed = true;
        }

        match group.note_ids.len() {
            0 => {
                changed = true;
                continue;
            }
            1 => {
                let remaining_id = &group.note_ids[0];
                if let Some(record) = records.iter_mut().find(|r| r.meta.id == *remaining_id) {
                    apply_group_state_to_note(&group, &mut record.meta);
                }
                changed = true;
                continue;
            }
            _ => {}
        }

        if group.id.is_empty() || !seen_group_ids.insert(group.id.clone()) {
            group.id = generate_unique_id(&mut seen_group_ids);
            changed = true;
        }

        if !group.note_ids.iter().any(|id| id == &group.active_note_id) {
            group.active_note_id = group.note_ids[0].clone();
            changed = true;
        }

        for note_id in &group.note_ids {
            if let Some(record) = records.iter_mut().find(|r| r.meta.id == *note_id) {
                if record.meta.visible != group.visible {
                    record.meta.visible = group.visible;
                    changed = true;
                }
                if record.meta.dock_edge != group.dock_edge {
                    record.meta.dock_edge = group.dock_edge;
                    changed = true;
                }
            }
        }

        kept_groups.push(group);
    }

    *groups = kept_groups;
    changed
}
