//! Incremental ACID binary cache powered by `redb` + `postcard`.
//!
//! Stores per-note `(size, mtime_ms, text, NoteInfo)` and per-attachment
//! `(size, mtime_ms, extracted_text)` (PDF + Windows OCR) in one embedded
//! `.redb` file per vault so updating a single note or PDF is O(1) instead of
//! rewriting the entire vault cache.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use redb::{Database, ReadableTable, TableDefinition};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use holocron_core::note_parser::NoteInfo;

const NOTES_TABLE: TableDefinition<&str, &[u8]> = TableDefinition::new("notes_v1");
const MEDIA_TABLE: TableDefinition<&str, &[u8]> = TableDefinition::new("media_text_v1");

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CachedEntry {
    pub size: u64,
    pub mtime_ms: u64,
    pub text: String,
    pub info: NoteInfo,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CachedMediaText {
    pub size: u64,
    pub mtime_ms: u64,
    pub text: String,
}

pub struct IncrementalCache {
    db: Option<Database>,
    notes_snapshot: HashMap<String, CachedEntry>,
    media_snapshot: HashMap<String, CachedMediaText>,
}

impl IncrementalCache {
    pub fn open(cache_dir: &Path, root: &Path) -> Self {
        let _ = fs::create_dir_all(cache_dir);
        let file = cache_file_path(cache_dir, &root.to_string_lossy());
        let db = Database::create(&file).ok().or_else(|| {
            // Corrupt or incompatible cache: recreate cleanly (cache is never source of truth).
            let _ = fs::remove_file(&file);
            Database::create(&file).ok()
        });

        let mut notes_snapshot = HashMap::new();
        let mut media_snapshot = HashMap::new();

        if let Some(ref database) = db {
            if let Ok(rx) = database.begin_read() {
                if let Ok(table) = rx.open_table(NOTES_TABLE) {
                    if let Ok(iter) = table.iter() {
                        for item in iter.flatten() {
                            if let Ok(entry) = postcard::from_bytes::<CachedEntry>(item.1.value()) {
                                notes_snapshot.insert(item.0.value().to_string(), entry);
                            }
                        }
                    }
                }
                if let Ok(table) = rx.open_table(MEDIA_TABLE) {
                    if let Ok(iter) = table.iter() {
                        for item in iter.flatten() {
                            if let Ok(entry) = postcard::from_bytes::<CachedMediaText>(item.1.value()) {
                                media_snapshot.insert(item.0.value().to_string(), entry);
                            }
                        }
                    }
                }
            }
        }

        Self {
            db,
            notes_snapshot,
            media_snapshot,
        }
    }

    /// Returns cached `(text, info)` if the file's size and mtime still match.
    pub fn get_note_if_current(&self, rel_path: &str, full_path: &Path) -> Option<(String, NoteInfo)> {
        let entry = self.notes_snapshot.get(rel_path)?;
        let (size, mtime_ms) = file_sig(full_path)?;
        if entry.size == size && entry.mtime_ms == mtime_ms {
            Some((entry.text.clone(), entry.info.clone()))
        } else {
            None
        }
    }

    /// Returns cached extracted PDF/OCR text if the attachment's size and mtime still match.
    pub fn get_media_if_current(&self, rel_path: &str, full_path: &Path) -> Option<String> {
        let entry = self.media_snapshot.get(rel_path)?;
        let (size, mtime_ms) = file_sig(full_path)?;
        if entry.size == size && entry.mtime_ms == mtime_ms {
            Some(entry.text.clone())
        } else {
            None
        }
    }

    /// Incrementally writes ONLY the newly parsed notes (and prunes deleted paths) in one ACID tx.
    pub fn update_notes_batch(
        &self,
        root: &Path,
        updated: &[(String, String, NoteInfo)],
        present_paths: &HashSet<String>,
    ) {
        let Some(ref db) = self.db else { return };
        let Ok(wx) = db.begin_write() else { return };
        {
            let Ok(mut table) = wx.open_table(NOTES_TABLE) else { return };
            for (rel, text, info) in updated {
                let full = root.join(rel.replace('/', std::path::MAIN_SEPARATOR_STR));
                if let Some((size, mtime_ms)) = file_sig(&full) {
                    let entry = CachedEntry {
                        size,
                        mtime_ms,
                        text: text.clone(),
                        info: info.clone(),
                    };
                    if let Ok(bytes) = postcard::to_allocvec(&entry) {
                        let _ = table.insert(rel.as_str(), bytes.as_slice());
                    }
                }
            }
            for old_key in self.notes_snapshot.keys() {
                if !present_paths.contains(old_key) {
                    let _ = table.remove(old_key.as_str());
                }
            }
        }
        let _ = wx.commit();
    }

    /// Incrementally writes newly extracted PDF/OCR attachment text in one ACID tx.
    pub fn update_media_batch(
        &self,
        root: &Path,
        updated: &[(String, String)],
        present_attachments: &HashSet<String>,
    ) {
        let Some(ref db) = self.db else { return };
        let Ok(wx) = db.begin_write() else { return };
        {
            let Ok(mut table) = wx.open_table(MEDIA_TABLE) else { return };
            for (rel, text) in updated {
                let full = root.join(rel.replace('/', std::path::MAIN_SEPARATOR_STR));
                if let Some((size, mtime_ms)) = file_sig(&full) {
                    let entry = CachedMediaText {
                        size,
                        mtime_ms,
                        text: text.clone(),
                    };
                    if let Ok(bytes) = postcard::to_allocvec(&entry) {
                        let _ = table.insert(rel.as_str(), bytes.as_slice());
                    }
                }
            }
            for old_key in self.media_snapshot.keys() {
                if !present_attachments.contains(old_key) {
                    let _ = table.remove(old_key.as_str());
                }
            }
        }
        let _ = wx.commit();
    }
}

/// Fast single-note incremental update called after saving an edited note.
pub fn upsert_single_note(cache_dir: &Path, root: &Path, rel: &str, text: &str, info: &NoteInfo) {
    let full = root.join(rel.replace('/', std::path::MAIN_SEPARATOR_STR));
    let Some((size, mtime_ms)) = file_sig(&full) else { return };
    let file = cache_file_path(cache_dir, &root.to_string_lossy());
    let Ok(db) = Database::create(&file) else { return };
    let Ok(wx) = db.begin_write() else { return };
    {
        if let Ok(mut table) = wx.open_table(NOTES_TABLE) {
            let entry = CachedEntry {
                size,
                mtime_ms,
                text: text.to_string(),
                info: info.clone(),
            };
            if let Ok(bytes) = postcard::to_allocvec(&entry) {
                let _ = table.insert(rel, bytes.as_slice());
            }
        }
    }
    let _ = wx.commit();
}

fn cache_file_path(cache_dir: &Path, root: &str) -> PathBuf {
    let mut hasher = Sha256::new();
    hasher.update(root.to_ascii_lowercase().as_bytes());
    let hex = format!("{:x}", hasher.finalize());
    cache_dir.join(format!("{}.redb", &hex[..16]))
}

fn file_sig(path: &Path) -> Option<(u64, u64)> {
    let meta = fs::metadata(path).ok()?;
    let mtime_ms = meta
        .modified()
        .ok()?
        .duration_since(UNIX_EPOCH)
        .ok()?
        .as_millis() as u64;
    Some((meta.len(), mtime_ms))
}
