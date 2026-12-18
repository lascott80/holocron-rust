//! Pure Rust core engine for Holocron (no UI or Tauri dependencies).

pub mod attachment_usage;
pub mod attachments;
pub mod auto_title;
pub mod daily_notes;
pub mod heading_links;
pub mod layout;
pub mod link_rewriter;
pub mod mentions;
pub mod merge;
pub mod note_parser;
pub mod paths;
pub mod properties;
pub mod quick_open;
pub mod sync_conflicts;
pub mod tag_tree;
pub mod trigram;
pub mod vault_index;
pub mod vault_scan;
pub mod vault_search;
