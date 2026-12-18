//! Pure Rust core engine for Holocron (no UI or Tauri dependencies).
//!
//! Mirrors `src/core/` from the TypeScript codebase so the backend can perform
//! parallel vault scanning, note parsing, backlink indexing, and full-text
//! search at native speed.

pub mod note_parser;
pub mod paths;
pub mod vault_index;
pub mod vault_scan;
