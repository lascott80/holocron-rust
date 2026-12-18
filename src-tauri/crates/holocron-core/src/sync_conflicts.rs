//! Sync conflict copy detection for Dropbox, OneDrive, Syncthing, and Nextcloud (UI-41).

use std::collections::HashMap;
use serde::{Deserialize, Serialize};
use crate::paths;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SyncConflict {
    pub copy: String,
    pub original: String,
    pub service: String,
    pub device: Option<String>,
}

pub fn find_sync_conflicts(all_paths: &[String], hostname: Option<&str>) -> Vec<SyncConflict> {
    let present: HashMap<String, &str> = all_paths
        .iter()
        .map(|p| (p.to_ascii_lowercase(), p.as_str()))
        .collect();

    let dropbox_re = regex::Regex::new(r"^(.+?) \((.+?)['’]s conflicted copy(?: \d{4}-\d{2}-\d{2})?(?: \(\d+\))?\)$").unwrap();
    let nextcloud_re = regex::Regex::new(r"(?i)^(.+?) \(conflicted copy(?: [^)]*)?\)$").unwrap();
    let syncthing_re = regex::Regex::new(r"^(.+)\.sync-conflict-\d{8}-\d{6}-([A-Z0-9]{7})$").unwrap();

    let mut out = Vec::new();

    for path in all_paths {
        let base = paths::basename(path);
        let dir = paths::dirname(path);
        let (stem, ext) = match base.rfind('.') {
            Some(dot) if dot > 0 => (&base[..dot], &base[dot..]),
            _ => (base, ""),
        };

        let matched: Option<(&str, String, Option<String>)> = if let Some(c) = dropbox_re.captures(stem) {
            Some(("Dropbox", c[1].to_string(), Some(c[2].to_string())))
        } else if let Some(c) = nextcloud_re.captures(stem) {
            Some(("Nextcloud", c[1].to_string(), None))
        } else if let Some(c) = syncthing_re.captures(stem) {
            Some(("Syncthing", c[1].to_string(), Some(c[2].to_string())))
        } else if let Some(host) = hostname {
            let suffix = format!("-{}", host.to_ascii_lowercase());
            let trimmed = stem.trim_end_matches(|c: char| c.is_ascii_digit()).trim_end_matches('-');
            let candidate_stem = if stem.to_ascii_lowercase().ends_with(&suffix) {
                Some(&stem[..stem.len() - suffix.len()])
            } else if trimmed.to_ascii_lowercase().ends_with(&suffix) {
                Some(&trimmed[..trimmed.len() - suffix.len()])
            } else {
                None
            };
            candidate_stem
                .filter(|s| !s.is_empty())
                .map(|orig| ("OneDrive", orig.to_string(), Some(host.to_string())))
        } else {
            None
        };

        if let Some((service, orig_stem, device)) = matched {
            let orig_rel = if dir.is_empty() {
                format!("{orig_stem}{ext}")
            } else {
                format!("{dir}/{orig_stem}{ext}")
            };
            if let Some(&orig_actual) = present.get(&orig_rel.to_ascii_lowercase()) {
                if orig_actual != path {
                    out.push(SyncConflict {
                        copy: path.clone(),
                        original: orig_actual.to_string(),
                        service: service.to_string(),
                        device,
                    });
                }
            }
        }
    }

    out.sort_by(|a, b| a.original.cmp(&b.original).then_with(|| a.copy.cmp(&b.copy)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_dropbox_onedrive_syncthing_and_nextcloud_conflicts() {
        let files = vec![
            "Plan.md".into(),
            "Plan (Lawrence's conflicted copy 2026-10-26).md".into(),
            "Plan-MYPC.md".into(),
            "Plan.sync-conflict-20261026-101530-ABCDEF1.md".into(),
            "Plan (conflicted copy 2026-10-26 101530).md".into(),
        ];
        let found = find_sync_conflicts(&files, Some("MYPC"));
        assert_eq!(found.len(), 4);
    }
}
