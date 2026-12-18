//! Attachment usage scanning, unused attachment cleanup, and Organise Attachments planning.

use std::collections::{HashMap, HashSet};
use serde::{Deserialize, Serialize};

use crate::attachments;
use crate::paths;

pub const UNUSED_FOLDER: &str = ".unused";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AttachmentCleanupItem {
    pub path: String,
    pub size: u64,
    pub is_image: bool,
    pub mentioned_in: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AttachmentMove {
    pub from: String,
    pub to: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkippedAttachment {
    pub path: String,
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AttachmentOrganiseView {
    pub moves: Vec<AttachmentMove>,
    pub skipped: Vec<SkippedAttachment>,
    pub notes_changed: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub move_notes: Option<HashMap<String, Vec<String>>>,
    pub scope: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AttachmentConfirmView {
    pub title: String,
    pub message: String,
    pub confirm_label: String,
    pub danger: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AttachmentLogEntry {
    pub id: String,
    pub date: String,
    pub kind: String,
    pub summary: String,
    pub moves: Vec<AttachmentMove>,
    #[serde(default)]
    pub undone: bool,
}

pub struct UsageReport {
    /// attachment vault path -> set of note paths linking to it
    pub used_by: HashMap<String, HashSet<String>>,
    /// attachment vault path -> notes mentioning its bare filename without a recognised link
    pub mentioned_by: HashMap<String, Vec<String>>,
}

/// Scans every note's text to build an attachment usage and plain-mention report.
pub fn analyze_usage(
    attachments_list: &[String],
    note_texts: &HashMap<String, String>,
) -> UsageReport {
    let mut used_by: HashMap<String, HashSet<String>> = HashMap::new();
    let mut mentioned_by: HashMap<String, Vec<String>> = HashMap::new();

    let wiki_re = regex::Regex::new(r"!?\[\[([^\[\]|#\n]+?)(?:[|#][^\[\]\n]*)?\]\]").unwrap();
    let md_re = regex::Regex::new(r"!?\[[^\]\n]*\]\(<?([^)\s>#]+)>?").unwrap();
    let html_re = regex::Regex::new(r#"(?i)<(?:img|video|audio|source)\b[^>]*\bsrc\s*=\s*["']([^"']+)["']"#).unwrap();

    for (note_path, text) in note_texts {
        let mut linked_in_note: HashSet<String> = HashSet::new();

        for caps in wiki_re.captures_iter(text) {
            let target = caps[1].trim();
            if let Some(resolved) = attachments::resolve_attachment(target, note_path, attachments_list) {
                linked_in_note.insert(resolved);
            }
        }
        for caps in md_re.captures_iter(text) {
            let raw = caps[1].trim();
            if raw.starts_with("http://") || raw.starts_with("https://") || raw.starts_with("data:") {
                continue;
            }
            if let Some(resolved) = attachments::resolve_attachment(raw, note_path, attachments_list) {
                linked_in_note.insert(resolved);
            }
        }
        for caps in html_re.captures_iter(text) {
            let raw = caps[1].trim();
            if raw.starts_with("http://") || raw.starts_with("https://") || raw.starts_with("data:") {
                continue;
            }
            if let Some(resolved) = attachments::resolve_attachment(raw, note_path, attachments_list) {
                linked_in_note.insert(resolved);
            }
        }

        for att in linked_in_note {
            used_by.entry(att).or_default().insert(note_path.clone());
        }
    }

    // Check unused attachments for plain-text filename mentions.
    for att in attachments_list {
        if used_by.contains_key(att) {
            continue;
        }
        let fname = paths::basename(att);
        if fname.len() < 4 {
            continue;
        }
        let fname_lower = fname.to_ascii_lowercase();
        let mut mentions = Vec::new();
        for (note_path, text) in note_texts {
            if text.to_ascii_lowercase().contains(&fname_lower) {
                mentions.push(note_path.clone());
            }
        }
        if !mentions.is_empty() {
            mentions.sort_by(|a, b| paths::natural_cmp(a, b));
            mentioned_by.insert(att.clone(), mentions);
        }
    }

    UsageReport { used_by, mentioned_by }
}

/// Plans moves for `Organise Attachments…` (per-note or single attachment folder).
pub fn plan_organise(
    attachments_list: &[String],
    usage: &UsageReport,
    attachment_folder: &str,
    per_note: bool,
    scope_note: Option<&str>,
) -> AttachmentOrganiseView {
    let base_folder = attachment_folder.trim().trim_matches('/');
    let root_folder = if base_folder.is_empty() { "Attachments" } else { base_folder };

    let mut moves = Vec::new();
    let mut move_notes: HashMap<String, Vec<String>> = HashMap::new();
    let mut affected_notes: HashSet<String> = HashSet::new();
    let mut planned_destinations: HashSet<String> = attachments_list
        .iter()
        .map(|a| a.to_ascii_lowercase())
        .collect();

    for att in attachments_list {
        let Some(users) = usage.used_by.get(att) else { continue };
        if let Some(scope) = scope_note {
            if !users.contains(scope) {
                continue;
            }
        }

        let target_dir = if per_note && users.len() == 1 {
            let only_note = users.iter().next().unwrap();
            let (clean, _) = attachments::sanitize_attachment_name(paths::stem(only_note), "Note");
            format!("{root_folder}/{clean}")
        } else {
            root_folder.to_string()
        };

        if paths::dirname(att).eq_ignore_ascii_case(&target_dir) {
            continue;
        }

        let fname = paths::basename(att);
        let (base, ext) = attachments::sanitize_attachment_name(fname, "Attachment");
        let mut n = 0usize;
        let dest = loop {
            let s = if n == 0 { base.clone() } else { format!("{base} {n}") };
            let f = if ext.is_empty() { s } else { format!("{s}.{ext}") };
            let cand = format!("{target_dir}/{f}");
            if planned_destinations.insert(cand.to_ascii_lowercase()) {
                break cand;
            }
            n += 1;
        };

        let mut user_list: Vec<String> = users.iter().cloned().collect();
        user_list.sort_by(|a, b| paths::natural_cmp(a, b));
        for u in &user_list {
            affected_notes.insert(u.clone());
        }
        move_notes.insert(att.clone(), user_list);
        moves.push(AttachmentMove {
            from: att.clone(),
            to: dest,
        });
    }

    AttachmentOrganiseView {
        moves,
        skipped: Vec::new(),
        notes_changed: affected_notes.len(),
        move_notes: Some(move_notes),
        scope: scope_note.map(|s| s.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_unused_attachments_and_plans_organise_moves() {
        let atts = vec!["photo.png".to_string(), "orphan.pdf".to_string()];
        let mut notes = HashMap::new();
        notes.insert("Notes/Trip.md".to_string(), "Look: ![[photo.png]]".to_string());

        let report = analyze_usage(&atts, &notes);
        assert!(report.used_by.contains_key("photo.png"));
        assert!(!report.used_by.contains_key("orphan.pdf"));

        let plan = plan_organise(&atts, &report, "Attachments", true, None);
        assert_eq!(plan.moves.len(), 1);
        assert_eq!(plan.moves[0].from, "photo.png");
        assert_eq!(plan.moves[0].to, "Attachments/Trip/photo.png");
    }
}
