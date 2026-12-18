//! Hierarchical tag tree (`project/alpha` nested under `project`) and tag renaming.

use std::collections::{HashMap, HashSet};
use serde::{Deserialize, Serialize};
use crate::paths;
use crate::vault_index::TagCount;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TagNode {
    pub tag: String,
    pub name: String,
    pub count: usize,
    pub total: usize,
    pub children: Vec<TagNode>,
}

pub const MAX_TAG_NODES: usize = 1000;

pub fn build_tag_tree(
    counts: &[TagCount],
    sort_by_name: bool,
    note_tags: &[Vec<String>],
) -> Vec<TagNode> {
    // Map lowercase tag path -> (display tag, exact count, children lowercase keys)
    let mut display: HashMap<String, String> = HashMap::new();
    let mut exact: HashMap<String, usize> = HashMap::new();
    let mut children_map: HashMap<String, HashSet<String>> = HashMap::new();
    let mut roots: HashSet<String> = HashSet::new();

    for tc in counts {
        let clean = tc.tag.trim_matches('/');
        if clean.is_empty() {
            continue;
        }
        let segments: Vec<&str> = clean.split('/').filter(|s| !s.is_empty()).collect();
        let mut acc = String::new();
        let mut prev_key: Option<String> = None;
        for (i, seg) in segments.iter().enumerate() {
            if i > 0 {
                acc.push('/');
            }
            acc.push_str(seg);
            let key = acc.to_ascii_lowercase();
            display.entry(key.clone()).or_insert_with(|| acc.clone());
            if let Some(parent) = &prev_key {
                children_map.entry(parent.clone()).or_default().insert(key.clone());
            } else {
                roots.insert(key.clone());
            }
            prev_key = Some(key);
        }
        if let Some(last_key) = prev_key {
            *exact.entry(last_key).or_insert(0) += tc.count;
        }
    }

    // Count unique notes per subtree prefix.
    let mut subtree_counts: HashMap<String, usize> = HashMap::new();
    for tags in note_tags {
        let mut seen_prefixes: HashSet<String> = HashSet::new();
        for tag in tags {
            let clean = tag.trim_matches('/');
            if clean.is_empty() {
                continue;
            }
            let lower = clean.to_ascii_lowercase();
            let mut idx = 0;
            while let Some(slash) = lower[idx..].find('/') {
                seen_prefixes.insert(lower[..idx + slash].to_string());
                idx += slash + 1;
            }
            seen_prefixes.insert(lower);
        }
        for p in seen_prefixes {
            *subtree_counts.entry(p).or_insert(0) += 1;
        }
    }

    fn build_node(
        key: &str,
        display: &HashMap<String, String>,
        exact: &HashMap<String, usize>,
        children_map: &HashMap<String, HashSet<String>>,
        subtree_counts: &HashMap<String, usize>,
        sort_by_name: bool,
    ) -> TagNode {
        let tag = display.get(key).cloned().unwrap_or_else(|| key.to_string());
        let name = tag.rsplit('/').next().unwrap_or(&tag).to_string();
        let count = *exact.get(key).unwrap_or(&0);
        let mut children: Vec<TagNode> = children_map
            .get(key)
            .map(|kids| {
                kids.iter()
                    .map(|k| build_node(k, display, exact, children_map, subtree_counts, sort_by_name))
                    .collect()
            })
            .unwrap_or_default();
        sort_nodes(&mut children, sort_by_name);
        let total = *subtree_counts.get(key).unwrap_or(&count);
        TagNode {
            tag,
            name,
            count,
            total,
            children,
        }
    }

    let mut tree: Vec<TagNode> = roots
        .iter()
        .map(|k| build_node(k, &display, &exact, &children_map, &subtree_counts, sort_by_name))
        .collect();
    sort_nodes(&mut tree, sort_by_name);
    tree.truncate(MAX_TAG_NODES);
    tree
}

fn sort_nodes(nodes: &mut [TagNode], sort_by_name: bool) {
    nodes.sort_by(|a, b| {
        if sort_by_name {
            paths::natural_cmp(&a.name, &b.name)
        } else {
            b.total.cmp(&a.total).then_with(|| paths::natural_cmp(&a.name, &b.name))
        }
    });
}

/// Renames `#from` (and nested `#from/child`) to `#to` in markdown body and frontmatter.
pub fn rename_tag_in_text(text: &str, from: &str, to: &str) -> Option<String> {
    let from_clean = from.trim().trim_start_matches('#');
    let to_clean = to.trim().trim_start_matches('#');
    if from_clean.is_empty() || to_clean.is_empty() || from_clean.eq_ignore_ascii_case(to_clean) {
        return None;
    }

    let escaped = regex::escape(from_clean);
    let inline_re = regex::Regex::new(&format!(r"(?i)(^|[\s(])#({escaped})(/[\w/-]*)?(\b|$)")).ok()?;
    let mut changed = false;
    let mut out_lines = Vec::new();
    let mut in_fence: Option<char> = None;

    for line in text.split('\n') {
        let trimmed = line.trim_start();
        if let Some(ch) = in_fence {
            if trimmed.starts_with(ch) && trimmed.chars().take_while(|&c| c == ch).count() >= 3 {
                in_fence = None;
            }
            out_lines.push(line.to_string());
            continue;
        }
        if trimmed.starts_with("```") {
            in_fence = Some('`');
            out_lines.push(line.to_string());
            continue;
        }
        if trimmed.starts_with("~~~") {
            in_fence = Some('~');
            out_lines.push(line.to_string());
            continue;
        }

        let replaced = inline_re.replace_all(line, |caps: &regex::Captures| {
            changed = true;
            let lead = &caps[1];
            let suffix = caps.get(3).map(|m| m.as_str()).unwrap_or("");
            let tail = &caps[4];
            format!("{lead}#{to_clean}{suffix}{tail}")
        });
        out_lines.push(replaced.into_owned());
    }

    if changed {
        Some(out_lines.join("\n"))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nests_tags_and_counts_unique_notes() {
        let counts = vec![
            TagCount { tag: "project/alpha".into(), count: 1 },
            TagCount { tag: "project/beta".into(), count: 1 },
        ];
        let note_tags = vec![vec!["project/alpha".into(), "project/beta".into()]];
        let tree = build_tag_tree(&counts, false, &note_tags);
        assert_eq!(tree.len(), 1);
        assert_eq!(tree[0].name, "project");
        assert_eq!(tree[0].count, 0);
        assert_eq!(tree[0].total, 1);
        assert_eq!(tree[0].children.len(), 2);
    }

    #[test]
    fn renames_nested_tags_skipping_code_fences() {
        let text = "Hello #old and #old/sub\n```\n#old\n```\n";
        let renamed = rename_tag_in_text(text, "old", "new").unwrap();
        assert!(renamed.contains("Hello #new and #new/sub"));
        assert!(renamed.contains("```\n#old\n```"));
    }
}
