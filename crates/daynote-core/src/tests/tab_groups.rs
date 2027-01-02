use std::fs;

use tempfile::tempdir;

use crate::*;

use super::load_records;

#[test]
fn tab_group_merge_standalone_and_additional_notes() {
    let dir = tempdir().unwrap();
    let store = NoteStore::new(dir.path().to_path_buf()).unwrap();
    let a = store
        .create_note(Some(CreateNoteInput {
            title: Some("标签A".to_string()),
            content: Some("content A".to_string()),
            x: Some(150.0),
            y: Some(250.0),
            width: Some(360.0),
            height: Some(420.0),
            pinned: Some(true),
            dock_edge: Some(DockEdge::Left),
            ..Default::default()
        }))
        .unwrap();
    let b = store
        .create_note(Some(CreateNoteInput {
            title: Some("标签B".to_string()),
            content: Some("content B".to_string()),
            ..Default::default()
        }))
        .unwrap();
    let c = store
        .create_note(Some(CreateNoteInput {
            title: Some("标签C".to_string()),
            content: Some("content C".to_string()),
            ..Default::default()
        }))
        .unwrap();
    let d = store
        .create_note(Some(CreateNoteInput {
            title: Some("标签D".to_string()),
            content: Some("content D".to_string()),
            ..Default::default()
        }))
        .unwrap();

    // Cannot create a 1-note group.
    assert!(store
        .merge_into_group(&a.meta.id, std::slice::from_ref(&a.meta.id), None)
        .is_err());

    // Merge two standalone notes A + B; group inherits A's geometry/state.
    let g1 = store
        .merge_into_group(&a.meta.id, std::slice::from_ref(&b.meta.id), None)
        .unwrap();
    assert_eq!(g1.note_ids, vec![a.meta.id.clone(), b.meta.id.clone()]);
    assert_eq!(g1.active_note_id, a.meta.id);
    assert_eq!(g1.x, 150.0);
    assert_eq!(g1.y, 250.0);
    assert_eq!(g1.width, 360.0);
    assert_eq!(g1.height, 420.0);
    assert!(g1.pinned);
    assert_eq!(g1.dock_edge, Some(DockEdge::Left));
    assert!(g1.visible);

    // Member B synced its dock_edge/visible to the group.
    let b_after = store.get_note(&b.meta.id).unwrap();
    assert_eq!(b_after.meta.dock_edge, Some(DockEdge::Left));
    assert!(b_after.meta.visible);

    // Merge 3rd note C by group id.
    let g2 = store
        .merge_into_group(&g1.id, std::slice::from_ref(&c.meta.id), None)
        .unwrap();
    assert_eq!(g2.id, g1.id);
    assert_eq!(
        g2.note_ids,
        vec![a.meta.id.clone(), b.meta.id.clone(), c.meta.id.clone()]
    );
    assert_eq!(g2.active_note_id, a.meta.id);

    // Merge 4th note D by passing member note B's id and activating D: keeps natural append order.
    let g3 = store
        .merge_into_group(&b.meta.id, std::slice::from_ref(&d.meta.id), Some(&d.meta.id))
        .unwrap();
    assert_eq!(g3.id, g1.id);
    assert_eq!(g3.active_note_id, d.meta.id);
    assert_eq!(
        g3.note_ids,
        vec![
            a.meta.id.clone(),
            b.meta.id.clone(),
            c.meta.id.clone(),
            d.meta.id.clone(),
        ]
    );

    // With explicit visible_slots = Some(2), activating overflow D promotes it into the visible slots.
    let g3b = store
        .merge_into_group_with_slots(&g1.id, &[], Some(&d.meta.id), Some(2))
        .unwrap();
    assert_eq!(g3b.id, g1.id);
    assert_eq!(g3b.active_note_id, d.meta.id);
    assert_eq!(
        g3b.note_ids,
        vec![
            a.meta.id.clone(),
            d.meta.id.clone(),
            b.meta.id.clone(),
            c.meta.id.clone(),
        ]
    );

    // Reload from disk and verify persistence & query helpers.
    let reloaded = NoteStore::new(dir.path().to_path_buf()).unwrap();
    let groups = reloaded.list_tab_groups().unwrap();
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].id, g1.id);
    assert_eq!(reloaded.get_tab_group(&g1.id).unwrap(), g3b);
    assert_eq!(
        reloaded.find_group_for_note(&c.meta.id).unwrap(),
        Some(g3b.clone())
    );

    // Markdown files remain pure and untouched.
    assert_eq!(fs::read_to_string(dir.path().join("标签A.md")).unwrap(), "content A");
    assert_eq!(fs::read_to_string(dir.path().join("标签D.md")).unwrap(), "content D");

    // Merging a member out of a 2-tab group into another standalone note dissolves the old group.
    let e = store
        .create_note(Some(CreateNoteInput {
            title: Some("标签E".to_string()),
            ..Default::default()
        }))
        .unwrap();
    let f = store
        .create_note(Some(CreateNoteInput {
            title: Some("标签F".to_string()),
            ..Default::default()
        }))
        .unwrap();
    let second_group = store
        .merge_into_group(&e.meta.id, std::slice::from_ref(&f.meta.id), None)
        .unwrap();
    store
        .patch_tab_group(
            &second_group.id,
            TabGroupPatch {
                x: Some(777.0),
                y: Some(888.0),
                pinned: Some(true),
                dock_edge: Some(Some(DockEdge::Top)),
                ..Default::default()
            },
        )
        .unwrap();
    // Move F into g1 -> second_group drops to [E] and dissolves into standalone E inheriting 777/888/Top/pinned!
    store
        .merge_into_group(&g1.id, std::slice::from_ref(&f.meta.id), None)
        .unwrap();
    assert!(store.find_group_for_note(&e.meta.id).unwrap().is_none());
    let e_standalone = store.get_note(&e.meta.id).unwrap();
    assert_eq!(e_standalone.meta.x, 777.0);
    assert_eq!(e_standalone.meta.y, 888.0);
    assert!(e_standalone.meta.pinned);
    assert_eq!(e_standalone.meta.dock_edge, Some(DockEdge::Top));
}

#[test]
fn tab_group_activate_promotes_overflow_and_reorder_validates() {
    let dir = tempdir().unwrap();
    let store = NoteStore::new(dir.path().to_path_buf()).unwrap();
    let a = store.create_note(Some(CreateNoteInput { title: Some("A".into()), ..Default::default() })).unwrap();
    let b = store.create_note(Some(CreateNoteInput { title: Some("B".into()), ..Default::default() })).unwrap();
    let c = store.create_note(Some(CreateNoteInput { title: Some("C".into()), ..Default::default() })).unwrap();
    let d = store.create_note(Some(CreateNoteInput { title: Some("D".into()), ..Default::default() })).unwrap();

    let group = store
        .merge_into_group(
            &a.meta.id,
            &[b.meta.id.clone(), c.meta.id.clone(), d.meta.id.clone()],
            None,
        )
        .unwrap();
    assert_eq!(
        group.note_ids,
        vec![a.meta.id.clone(), b.meta.id.clone(), c.meta.id.clone(), d.meta.id.clone()]
    );
    assert_eq!(group.active_note_id, a.meta.id);

    // Activating index 1 (B) with 2 visible slots keeps order unchanged.
    let after_b = store
        .activate_group_tab_with_slots(&group.id, &b.meta.id, Some(2))
        .unwrap();
    assert_eq!(
        after_b.note_ids,
        vec![a.meta.id.clone(), b.meta.id.clone(), c.meta.id.clone(), d.meta.id.clone()]
    );
    assert_eq!(after_b.active_note_id, b.meta.id);

    // Activating overflow C (index 2) with 2 slots while active B is at slot 1 puts C at slot 0, keeps B at slot 1.
    let after_c = store
        .activate_group_tab_with_slots(&group.id, &c.meta.id, Some(2))
        .unwrap();
    assert_eq!(
        after_c.note_ids,
        vec![c.meta.id.clone(), b.meta.id.clone(), a.meta.id.clone(), d.meta.id.clone()]
    );
    assert_eq!(after_c.active_note_id, c.meta.id);

    // Activating overflow D (index 3) with 2 slots while active C is at slot 0 puts D at slot 1, keeps C at slot 0.
    let after_d = store
        .activate_group_tab_with_slots(&group.id, &d.meta.id, Some(2))
        .unwrap();
    assert_eq!(
        after_d.note_ids,
        vec![c.meta.id.clone(), d.meta.id.clone(), b.meta.id.clone(), a.meta.id.clone()]
    );
    assert_eq!(after_d.active_note_id, d.meta.id);

    // Default activation without visible slots only updates active_note_id and never reorders.
    let after_none = store.activate_group_tab(&group.id, &b.meta.id).unwrap();
    assert_eq!(
        after_none.note_ids,
        vec![c.meta.id.clone(), d.meta.id.clone(), b.meta.id.clone(), a.meta.id.clone()]
    );
    assert_eq!(after_none.active_note_id, b.meta.id);

    // Activating index 2/3 with 4 visible slots leaves order untouched.
    let after_slots4 = store
        .activate_group_tab_with_slots(&group.id, &a.meta.id, Some(4))
        .unwrap();
    assert_eq!(
        after_slots4.note_ids,
        vec![c.meta.id.clone(), d.meta.id.clone(), b.meta.id.clone(), a.meta.id.clone()]
    );
    assert_eq!(after_slots4.active_note_id, a.meta.id);

    // Re-activate B (slot 2, still inside 3 slots) then activate overflow A (index 3) with 3 slots:
    // A promotes to slot 1 and the previously active B stays visible at slot 2.
    store
        .activate_group_tab_with_slots(&group.id, &b.meta.id, Some(3))
        .unwrap();
    let after_slots3 = store
        .activate_group_tab_with_slots(&group.id, &a.meta.id, Some(3))
        .unwrap();
    assert_eq!(
        after_slots3.note_ids,
        vec![c.meta.id.clone(), a.meta.id.clone(), b.meta.id.clone(), d.meta.id.clone()]
    );
    assert_eq!(after_slots3.active_note_id, a.meta.id);

    // Reorder: rejects missing/duplicate/unknown ids.
    assert!(store
        .reorder_group_tabs(&group.id, &[c.meta.id.clone(), d.meta.id.clone()])
        .is_err());
    assert!(store
        .reorder_group_tabs(
            &group.id,
            &[c.meta.id.clone(), c.meta.id.clone(), b.meta.id.clone(), a.meta.id.clone()]
        )
        .is_err());

    // Valid reorder keeping active A in top 2.
    let reordered1 = store
        .reorder_group_tabs(
            &group.id,
            &[a.meta.id.clone(), c.meta.id.clone(), b.meta.id.clone(), d.meta.id.clone()],
        )
        .unwrap();
    assert_eq!(
        reordered1.note_ids,
        vec![a.meta.id.clone(), c.meta.id.clone(), b.meta.id.clone(), d.meta.id.clone()]
    );
    assert_eq!(reordered1.active_note_id, a.meta.id);

    // Valid reorder moving active A to index 3 keeps user-explicit order and preserves active_note_id.
    let reordered2 = store
        .reorder_group_tabs(
            &group.id,
            &[c.meta.id.clone(), b.meta.id.clone(), d.meta.id.clone(), a.meta.id.clone()],
        )
        .unwrap();
    assert_eq!(
        reordered2.note_ids,
        vec![c.meta.id.clone(), b.meta.id.clone(), d.meta.id.clone(), a.meta.id.clone()]
    );
    assert_eq!(reordered2.active_note_id, a.meta.id);
}

#[test]
fn tab_group_detach_from_three_and_dissolve_from_two() {
    let dir = tempdir().unwrap();
    let store = NoteStore::new(dir.path().to_path_buf()).unwrap();
    let a = store
        .create_note(Some(CreateNoteInput {
            title: Some("NoteA".into()),
            content: Some("body A".into()),
            ..Default::default()
        }))
        .unwrap();
    let b = store
        .create_note(Some(CreateNoteInput {
            title: Some("NoteB".into()),
            content: Some("body B".into()),
            ..Default::default()
        }))
        .unwrap();
    let c = store
        .create_note(Some(CreateNoteInput {
            title: Some("NoteC".into()),
            content: Some("body C".into()),
            ..Default::default()
        }))
        .unwrap();

    let group = store
        .merge_into_group(&a.meta.id, &[b.meta.id.clone(), c.meta.id.clone()], None)
        .unwrap();
    store
        .patch_tab_group(
            &group.id,
            TabGroupPatch {
                x: Some(300.0),
                y: Some(400.0),
                width: Some(450.0),
                height: Some(520.0),
                pinned: Some(true),
                collapsed: Some(true),
                visible: Some(true),
                dock_edge: Some(Some(DockEdge::Right)),
                active_note_id: None,
            },
        )
        .unwrap();

    // Detach B from 3-tab group with default offset (+24, +24).
    let out1 = store
        .detach_note_from_group(&group.id, &b.meta.id, None, None, true)
        .unwrap();
    assert_eq!(out1.detached_note.meta.id, b.meta.id);
    assert_eq!(out1.detached_note.content, "body B");
    assert_eq!(out1.detached_note.meta.x, 324.0);
    assert_eq!(out1.detached_note.meta.y, 424.0);
    assert!(out1.detached_note.meta.visible);
    assert_eq!(out1.detached_note.meta.dock_edge, None);
    assert!(!out1.detached_note.meta.collapsed);
    assert!(out1.dissolved_note.is_none());
    let rem = out1.remaining_group.expect("group should remain with 2 tabs");
    assert_eq!(rem.note_ids, vec![a.meta.id.clone(), c.meta.id.clone()]);
    assert_eq!(rem.active_note_id, a.meta.id);

    // Detach active note A from 2-tab group -> auto-dissolves into standalone note C inheriting group state.
    let out2 = store
        .detach_note_from_group(&group.id, &a.meta.id, Some(610.0), Some(720.0), false)
        .unwrap();
    assert_eq!(out2.detached_note.meta.id, a.meta.id);
    assert_eq!(out2.detached_note.content, "body A");
    assert_eq!(out2.detached_note.meta.x, 610.0);
    assert_eq!(out2.detached_note.meta.y, 720.0);
    assert!(!out2.detached_note.meta.visible);
    assert_eq!(out2.detached_note.meta.dock_edge, None);
    assert!(!out2.detached_note.meta.collapsed);
    assert!(out2.remaining_group.is_none());

    let dissolved = out2.dissolved_note.expect("C should be dissolved standalone note");
    assert_eq!(dissolved.meta.id, c.meta.id);
    assert_eq!(dissolved.content, "body C");
    assert_eq!(dissolved.meta.x, 300.0);
    assert_eq!(dissolved.meta.y, 400.0);
    assert_eq!(dissolved.meta.width, 450.0);
    assert_eq!(dissolved.meta.height, 520.0);
    assert!(dissolved.meta.pinned);
    assert!(dissolved.meta.collapsed);
    assert!(dissolved.meta.visible);
    assert_eq!(dissolved.meta.dock_edge, Some(DockEdge::Right));

    assert!(store.list_tab_groups().unwrap().is_empty());
    assert!(store.find_group_for_note(&c.meta.id).unwrap().is_none());
}

#[test]
fn note_writes_preserve_tab_groups_and_group_patches_mirror_members() {
    let dir = tempdir().unwrap();
    let store = NoteStore::new(dir.path().to_path_buf()).unwrap();
    let a = store
        .create_note(Some(CreateNoteInput {
            title: Some("组内A".into()),
            content: Some("old A".into()),
            ..Default::default()
        }))
        .unwrap();
    let b = store
        .create_note(Some(CreateNoteInput {
            title: Some("组内B".into()),
            content: Some("old B".into()),
            ..Default::default()
        }))
        .unwrap();

    let group = store
        .merge_into_group(&a.meta.id, std::slice::from_ref(&b.meta.id), None)
        .unwrap();

    // Patch note content & UI metadata.
    store
        .patch_note(
            &a.meta.id,
            NotePatch {
                content: Some("updated A".into()),
                color: Some(NoteColor::Sky),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(store.list_tab_groups().unwrap().len(), 1);

    // Rename note in-app.
    store.rename_note(&a.meta.id, "组内A改名").unwrap();
    assert_eq!(store.list_tab_groups().unwrap().len(), 1);

    // set_geometry / set_dock_edge / create_note / handle_external_rename.
    store
        .set_geometry(&b.meta.id, 10.0, 20.0, 300.0, Some(350.0))
        .unwrap();
    store.set_dock_edge(&b.meta.id, None).unwrap();
    let _c = store.create_note(None).unwrap();
    fs::rename(dir.path().join("组内B.md"), dir.path().join("组内B外改.md")).unwrap();
    store
        .handle_external_rename("组内B.md", "组内B外改.md")
        .unwrap();

    let groups = store.list_tab_groups().unwrap();
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].id, group.id);
    assert_eq!(groups[0].note_ids, vec![a.meta.id.clone(), b.meta.id.clone()]);

    // Group geometry & dock_edge helpers + JSON null clearing dockEdge.
    let moved = store
        .set_tab_group_geometry(&group.id, 50.0, 60.0, 410.0, 510.0)
        .unwrap();
    assert_eq!((moved.x, moved.y, moved.width, moved.height), (50.0, 60.0, 410.0, 510.0));

    let docked = store
        .set_tab_group_dock_edge(&group.id, Some(DockEdge::Left))
        .unwrap();
    assert_eq!(docked.dock_edge, Some(DockEdge::Left));
    assert_eq!(store.get_note(&a.meta.id).unwrap().meta.dock_edge, Some(DockEdge::Left));
    assert_eq!(store.get_note(&b.meta.id).unwrap().meta.dock_edge, Some(DockEdge::Left));

    let clear_patch: TabGroupPatch =
        serde_json::from_str(r#"{"visible": false, "dockEdge": null}"#).unwrap();
    let cleared = store.patch_tab_group(&group.id, clear_patch).unwrap();
    assert!(!cleared.visible);
    assert_eq!(cleared.dock_edge, None);
    let a_note = store.get_note(&a.meta.id).unwrap();
    let b_note = store.get_note(&b.meta.id).unwrap();
    assert!(!a_note.meta.visible);
    assert!(!b_note.meta.visible);
    assert_eq!(a_note.meta.dock_edge, None);
    assert_eq!(b_note.meta.dock_edge, None);
}

#[test]
fn deleting_or_externally_removing_note_normalizes_and_dissolves_group() {
    let dir = tempdir().unwrap();
    let store = NoteStore::new(dir.path().to_path_buf()).unwrap();
    let a = store.create_note(Some(CreateNoteInput { title: Some("DelA".into()), ..Default::default() })).unwrap();
    let b = store.create_note(Some(CreateNoteInput { title: Some("DelB".into()), ..Default::default() })).unwrap();
    let c = store.create_note(Some(CreateNoteInput { title: Some("DelC".into()), ..Default::default() })).unwrap();

    let group = store
        .merge_into_group(&a.meta.id, &[b.meta.id.clone(), c.meta.id.clone()], Some(&b.meta.id))
        .unwrap();
    store
        .patch_tab_group(
            &group.id,
            TabGroupPatch {
                x: Some(420.0),
                y: Some(180.0),
                width: Some(390.0),
                height: Some(460.0),
                pinned: Some(true),
                collapsed: Some(true),
                visible: Some(true),
                dock_edge: Some(Some(DockEdge::Right)),
                active_note_id: None,
            },
        )
        .unwrap();

    // Deleting active note B shrinks group to [A, C] and falls back active_note_id to A.
    store.delete_note(&b.meta.id).unwrap();
    let after_del = store.get_tab_group(&group.id).unwrap();
    assert_eq!(after_del.note_ids, vec![a.meta.id.clone(), c.meta.id.clone()]);
    assert_eq!(after_del.active_note_id, a.meta.id);

    // Externally removing DelC.md + sync_directory dissolves group into standalone A inheriting group state.
    fs::remove_file(dir.path().join("DelC.md")).unwrap();
    let report = store.sync_directory().unwrap();
    assert_eq!(report.removed, vec![c.meta.id.clone()]);
    assert!(store.list_tab_groups().unwrap().is_empty());

    let a_after = store.get_note(&a.meta.id).unwrap();
    assert_eq!(a_after.meta.x, 420.0);
    assert_eq!(a_after.meta.y, 180.0);
    assert_eq!(a_after.meta.width, 390.0);
    assert_eq!(a_after.meta.height, 460.0);
    assert!(a_after.meta.pinned);
    assert!(a_after.meta.collapsed);
    assert!(a_after.meta.visible);
    assert_eq!(a_after.meta.dock_edge, Some(DockEdge::Right));

    // Legacy meta.json (bare JSON array or missing groups key) loads cleanly via load_document.
    let existing_records = load_records(dir.path());
    fs::write(
        dir.path().join(".daynote").join("meta.json"),
        serde_json::to_string_pretty(&existing_records).unwrap(),
    )
    .unwrap();
    let doc = MetaStore::new(dir.path()).load_document().unwrap();
    assert_eq!(doc.notes.len(), 1);
    assert!(doc.groups.is_empty());
}
