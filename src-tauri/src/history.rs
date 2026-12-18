//! Per-note version history snapshots stored outside the vault (HIS-01…HIS-04).

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::vault::{now_ms, write_atomic};

const HISTORY_INTERVAL_MS: u64 = 5 * 60 * 1000;
const HISTORY_MAX_PER_NOTE: usize = 100;
const HISTORY_MAX_AGE_MS: u64 = 30 * 24 * 60 * 60 * 1000;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VersionInfo {
    pub id: String,
    pub date: u64,
    pub size: u64,
}

pub struct NoteHistory {
    vault_dir: PathBuf,
    latest: HashMap<String, (String, u64)>,
}

impl NoteHistory {
    pub fn new(base_dir: &Path, vault_root: &Path) -> Self {
        let vault_dir = base_dir.join(short_hash(&vault_root.to_string_lossy().to_ascii_lowercase()));
        Self {
            vault_dir,
            latest: HashMap::new(),
        }
    }

    fn note_dir(&self, note_path: &str) -> PathBuf {
        self.vault_dir.join(short_hash(&note_path.to_ascii_lowercase()))
    }

    pub fn record(&mut self, note_path: &str, text: &str) {
        let now = now_ms();
        let dir = self.note_dir(note_path);
        let key = note_path.to_ascii_lowercase();

        // Coalesce writes within 5 minutes in the same session.
        if let Some((last_id, last_ms)) = self.latest.get(&key) {
            if now.saturating_sub(*last_ms) < HISTORY_INTERVAL_MS {
                let target = dir.join(format!("{last_id}.md"));
                let _ = write_atomic(&target, text);
                return;
            }
        }

        let id = now.to_string();
        let target = dir.join(format!("{id}.md"));
        if write_atomic(&target, text).is_ok() {
            self.latest.insert(key, (id, now));
            self.prune_note(&dir, now);
        }
    }

    fn prune_note(&self, dir: &Path, now: u64) {
        let Ok(rd) = fs::read_dir(dir) else { return };
        let mut items: Vec<(u64, PathBuf)> = rd
            .flatten()
            .filter_map(|e| {
                let p = e.path();
                let stem = p.file_stem()?.to_str()?;
                let ts = stem.parse::<u64>().ok()?;
                Some((ts, p))
            })
            .collect();
        items.sort_by(|a, b| b.0.cmp(&a.0));

        for (i, (ts, path)) in items.into_iter().enumerate() {
            if i >= HISTORY_MAX_PER_NOTE || now.saturating_sub(ts) > HISTORY_MAX_AGE_MS {
                let _ = fs::remove_file(path);
            }
        }
    }

    pub fn list(&self, note_path: &str) -> Vec<VersionInfo> {
        let dir = self.note_dir(note_path);
        let Ok(rd) = fs::read_dir(&dir) else {
            return Vec::new();
        };
        let mut out: Vec<VersionInfo> = rd
            .flatten()
            .filter_map(|e| {
                let p = e.path();
                let stem = p.file_stem()?.to_str()?;
                let date = stem.parse::<u64>().ok()?;
                let size = e.metadata().ok()?.len();
                Some(VersionInfo {
                    id: stem.to_string(),
                    date,
                    size,
                })
            })
            .collect();
        out.sort_by(|a, b| b.date.cmp(&a.date));
        out
    }

    pub fn read(&self, note_path: &str, id: &str) -> Option<String> {
        if !id.chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
        fs::read_to_string(self.note_dir(note_path).join(format!("{id}.md"))).ok()
    }

    pub fn total_size(&self) -> u64 {
        dir_size(&self.vault_dir)
    }

    pub fn clear(&mut self) {
        self.latest.clear();
        let _ = fs::remove_dir_all(&self.vault_dir);
    }
}

fn short_hash(text: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(text.as_bytes());
    let hex = format!("{:x}", hasher.finalize());
    hex[..20].to_string()
}

fn dir_size(path: &Path) -> u64 {
    let Ok(rd) = fs::read_dir(path) else { return 0 };
    let mut total = 0u64;
    for entry in rd.flatten() {
        let p = entry.path();
        if p.is_dir() {
            total += dir_size(&p);
        } else if let Ok(m) = entry.metadata() {
            total += m.len();
        }
    }
    total
}
