//! Binary index cache (`postcard`) storing each note's size, mtime, text, and
//! pre-parsed `NoteInfo`, so reopening a large vault skips re-reading and
//! re-parsing unchanged `.md` files.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use holocron_core::note_parser::NoteInfo;

const FORMAT_VERSION: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CachedEntry {
    pub size: u64,
    pub mtime_ms: u64,
    pub text: String,
    pub info: NoteInfo,
}

#[derive(Debug, Serialize, Deserialize)]
struct CacheBlob {
    format: u32,
    root: String,
    entries: HashMap<String, CachedEntry>,
}

pub struct BinaryIndexCache {
    entries: HashMap<String, CachedEntry>,
}

impl BinaryIndexCache {
    pub fn load(cache_dir: &Path, root: &Path) -> Self {
        let root_str = root.to_string_lossy().to_string();
        let file = cache_file_path(cache_dir, &root_str);
        let entries = fs::read(&file)
            .ok()
            .and_then(|bytes| postcard::from_bytes::<CacheBlob>(&bytes).ok())
            .filter(|blob| blob.format == FORMAT_VERSION && blob.root.eq_ignore_ascii_case(&root_str))
            .map(|blob| blob.entries)
            .unwrap_or_default();

        Self { entries }
    }

    /// Returns cached `(text, info)` if the file's size and mtime still match.
    pub fn get_if_current(&self, rel_path: &str, full_path: &Path) -> Option<(String, NoteInfo)> {
        let entry = self.entries.get(rel_path)?;
        let (size, mtime_ms) = file_sig(full_path)?;
        if entry.size == size && entry.mtime_ms == mtime_ms {
            Some((entry.text.clone(), entry.info.clone()))
        } else {
            None
        }
    }

    pub fn save_snapshot(
        cache_dir: &Path,
        root: &Path,
        texts: &HashMap<String, String>,
        notes: &HashMap<String, NoteInfo>,
    ) {
        let root_str = root.to_string_lossy().to_string();
        let file = cache_file_path(cache_dir, &root_str);
        let mut entries = HashMap::with_capacity(texts.len());
        for (rel, text) in texts {
            if let Some(info) = notes.get(rel) {
                let full = root.join(rel.replace('/', std::path::MAIN_SEPARATOR_STR));
                if let Some((size, mtime_ms)) = file_sig(&full) {
                    entries.insert(
                        rel.clone(),
                        CachedEntry {
                            size,
                            mtime_ms,
                            text: text.clone(),
                            info: info.clone(),
                        },
                    );
                }
            }
        }

        let blob = CacheBlob {
            format: FORMAT_VERSION,
            root: root_str,
            entries,
        };
        if let Ok(bytes) = postcard::to_allocvec(&blob) {
            if let Some(parent) = file.parent() {
                let _ = fs::create_dir_all(parent);
            }
            let tmp = file.with_extension("bin.tmp");
            if fs::write(&tmp, bytes).is_ok() {
                let _ = fs::rename(&tmp, &file);
            }
        }
    }

    #[allow(dead_code)]
    pub fn len(&self) -> usize {
        self.entries.len()
    }
}

fn cache_file_path(cache_dir: &Path, root: &str) -> PathBuf {
    let mut hasher = Sha256::new();
    hasher.update(root.to_ascii_lowercase().as_bytes());
    let hex = format!("{:x}", hasher.finalize());
    cache_dir.join(format!("{}.bin", &hex[..16]))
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
