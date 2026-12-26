pub mod assets;
pub mod error;
pub mod file_id;
pub mod markdown;
pub mod meta_store;
pub mod model;
pub mod store;

pub use assets::{
    extract_all_local_asset_refs, extract_markdown_image_refs, is_supported_image_extension,
    normalize_asset_ref, resolve_cleanup_asset_path, scan_unreferenced_assets, UnreferencedAsset,
    UnreferencedAssetsScan, DEFAULT_ASSET_CLEANUP_GRACE_PERIOD,
};
pub use error::CoreError;
pub use file_id::read_file_id;
pub use markdown::{
    content_hash, extract_legacy_daynote_frontmatter, normalize_markdown_content,
    parse_note_markdown, serialize_note_markdown, sha256_hex, LegacyFrontmatter,
};
pub use meta_store::{MetaDocument, MetaStore, NoteRecord};
pub use model::{
    CreateNoteInput, DetachTabOutcome, DirectorySwitchMode, DockEdge, Note, NoteColor, NoteMeta,
    NotePatch, TabGroupMeta, TabGroupPatch,
};
pub use store::{validate_title, NoteStore, SyncReport, UnreadableFile};

#[cfg(test)]
mod tests;
