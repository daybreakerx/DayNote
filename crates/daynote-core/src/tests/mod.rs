mod assets_and_edge;
mod migration;
mod note_crud;
mod sync_rename;
mod tab_groups;

use std::fs;
use std::path::Path;

use sha2::{Digest, Sha256};

use crate::*;

fn sha256_hex(content: &str) -> String {
    let normalized = content.replace("\r\n", "\n");
    let digest = Sha256::digest(normalized.as_bytes());
    digest
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>()
}

fn load_records(dir: &Path) -> Vec<NoteRecord> {
    MetaStore::new(dir).load().unwrap()
}

fn record_by_id(dir: &Path, id: &str) -> NoteRecord {
    load_records(dir)
        .into_iter()
        .find(|record| record.meta.id == id)
        .expect("record not found")
}

fn write_file(dir: &Path, name: &str, content: &str) {
    fs::create_dir_all(dir).unwrap();
    fs::write(dir.join(name), content).unwrap();
}

fn md_file_names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.file_name().to_string_lossy().to_string())
        .filter(|name| name.ends_with(".md") && !name.starts_with('.'))
        .collect();
    names.sort();
    names
}

fn assert_no_tmp_files(dir: &Path) {
    for path in [dir.to_path_buf(), dir.join(".daynote")] {
        if !path.is_dir() {
            continue;
        }
        for entry in fs::read_dir(&path).unwrap() {
            let name = entry.unwrap().file_name().to_string_lossy().to_string();
            assert!(!name.ends_with(".tmp"), "leftover temp file: {name}");
        }
    }
}
