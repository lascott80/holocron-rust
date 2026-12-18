//! In-memory vault index: parsed metadata, inverted backlinks, tags, properties,
//! graph data, tasks, and parallel full-text search.

use std::collections::{HashMap, HashSet};

use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use crate::note_parser::{self, NoteInfo, Task};
use crate::paths;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Backlink {
    pub source: String,
    pub title: String,
    pub contexts: Vec<String>,
    pub lines: Vec<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OutgoingLink {
    pub target: String,
    pub resolved: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TagCount {
    pub tag: String,
    pub count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NoteTasks {
    pub path: String,
    pub title: String,
    pub tasks: Vec<Task>,
    pub open: usize,
    pub total: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphNode {
    pub id: String,
    pub title: String,
    pub tags: Vec<String>,
    pub missing: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphData {
    pub nodes: Vec<GraphNode>,
    pub edges: Vec<(String, String)>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchRange {
    pub location: usize,
    pub length: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LineMatch {
    pub line: usize,
    pub text: String,
    pub ranges: Vec<SearchRange>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchHit {
    pub path: String,
    pub title: String,
    pub match_count: usize,
    pub lines: Vec<LineMatch>,
    pub title_matches: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchOutcome {
    pub hits: Vec<SearchHit>,
    pub total_matches: usize,
    pub truncated: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct VaultIndex {
    pub notes: HashMap<String, NoteInfo>,
    pub texts: HashMap<String, String>,
    /// Lowercase stem / path without ext → list of matching vault paths.
    by_stem: HashMap<String, Vec<String>>,
    by_path_lower: HashMap<String, String>,
    pub revision: u64,
}

impl VaultIndex {
    pub fn rebuild_from_texts(&mut self, all_paths: &[String], entries: Vec<(String, String)>) {
        // Parse all notes in parallel across CPU cores!
        let parsed: Vec<(String, String, NoteInfo)> = entries
            .into_par_iter()
            .map(|(path, text)| {
                let info = note_parser::parse(&text);
                (path, text, info)
            })
            .collect();

        self.notes.clear();
        self.texts.clear();
        for (path, text, info) in parsed {
            self.texts.insert(path.clone(), text);
            self.notes.insert(path, info);
        }
        self.rebuild_resolver(all_paths);
        self.revision += 1;
    }

    pub fn update_note(&mut self, path: &str, text: String, all_paths: &[String]) {
        let info = note_parser::parse(&text);
        self.texts.insert(path.to_string(), text);
        self.notes.insert(path.to_string(), info);
        self.rebuild_resolver(all_paths);
        self.revision += 1;
    }

    pub fn remove_note(&mut self, path: &str, all_paths: &[String]) {
        self.texts.remove(path);
        self.notes.remove(path);
        self.rebuild_resolver(all_paths);
        self.revision += 1;
    }

    fn rebuild_resolver(&mut self, all_paths: &[String]) {
        self.by_stem.clear();
        self.by_path_lower.clear();
        for p in all_paths {
            let no_ext = paths::without_extension(p).to_ascii_lowercase();
            self.by_path_lower.insert(no_ext, p.clone());
            self.by_path_lower.insert(p.to_ascii_lowercase(), p.clone());
            let s = paths::stem(p).to_ascii_lowercase();
            self.by_stem.entry(s).or_default().push(p.clone());
        }
    }

    pub fn resolve_link(&self, target: &str) -> Option<String> {
        let clean = target.trim().replace('\\', "/");
        if clean.is_empty() {
            return None;
        }
        let lower = clean.to_ascii_lowercase();
        if let Some(exact) = self.by_path_lower.get(&lower) {
            return Some(exact.clone());
        }
        let stem_key = paths::stem(&clean).to_ascii_lowercase();
        self.by_stem.get(&stem_key).and_then(|v| v.first()).cloned()
    }

    pub fn backlinks(&self, target_path: &str) -> Vec<Backlink> {
        let mut results = Vec::new();
        for (source, info) in &self.notes {
            if source == target_path {
                continue;
            }
            let mut contexts = Vec::new();
            let mut lines = Vec::new();
            for (link, line_no, ctx) in &info.link_lines {
                if self.resolve_link(link).as_deref() == Some(target_path) {
                    contexts.push(ctx.clone());
                    lines.push(*line_no);
                }
            }
            if !contexts.is_empty() {
                results.push(Backlink {
                    source: source.clone(),
                    title: paths::stem(source).to_string(),
                    contexts,
                    lines,
                });
            }
        }
        results.sort_by(|a, b| paths::natural_cmp(&a.title, &b.title));
        results
    }

    pub fn outgoing_links(&self, path: &str) -> Vec<OutgoingLink> {
        let Some(info) = self.notes.get(path) else {
            return Vec::new();
        };
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for link in &info.links {
            if seen.insert(link.to_ascii_lowercase()) {
                out.push(OutgoingLink {
                    target: link.clone(),
                    resolved: self.resolve_link(link),
                });
            }
        }
        out
    }

    pub fn tag_counts(&self) -> Vec<TagCount> {
        let mut counts: HashMap<String, (String, usize)> = HashMap::new();
        for info in self.notes.values() {
            for tag in &info.tags {
                let key = tag.to_ascii_lowercase();
                counts
                    .entry(key)
                    .and_modify(|(_, c)| *c += 1)
                    .or_insert_with(|| (tag.clone(), 1));
            }
        }
        let mut list: Vec<TagCount> = counts
            .into_values()
            .map(|(tag, count)| TagCount { tag, count })
            .collect();
        list.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| paths::natural_cmp(&a.tag, &b.tag)));
        list
    }

    pub fn all_tasks(&self) -> Vec<NoteTasks> {
        let mut list: Vec<NoteTasks> = self
            .notes
            .iter()
            .filter(|(_, info)| !info.tasks.is_empty())
            .map(|(path, info)| {
                let open = info.tasks.iter().filter(|t| !t.done).count();
                let total = info.tasks.len();
                NoteTasks {
                    path: path.clone(),
                    title: paths::stem(path).to_string(),
                    tasks: info.tasks.clone(),
                    open,
                    total,
                }
            })
            .collect();
        list.sort_by(|a, b| paths::natural_cmp(&a.path, &b.path));
        list
    }

    pub fn graph_data(&self) -> GraphData {
        let mut nodes: Vec<GraphNode> = self
            .notes
            .iter()
            .map(|(path, info)| GraphNode {
                id: path.clone(),
                title: paths::stem(path).to_string(),
                tags: info.tags.clone(),
                missing: false,
            })
            .collect();
        let mut missing_ids = HashSet::new();
        let mut edges = Vec::new();
        let mut edge_seen = HashSet::new();

        for (source, info) in &self.notes {
            for link in &info.links {
                let target_id = match self.resolve_link(link) {
                    Some(resolved) => resolved,
                    None => {
                        let mid = format!("missing:{link}");
                        if missing_ids.insert(mid.clone()) {
                            nodes.push(GraphNode {
                                id: mid.clone(),
                                title: link.clone(),
                                tags: Vec::new(),
                                missing: true,
                            });
                        }
                        mid
                    }
                };
                if target_id != *source && edge_seen.insert((source.clone(), target_id.clone())) {
                    edges.push((source.clone(), target_id));
                }
            }
        }

        GraphData { nodes, edges }
    }

    /// Parallel full-text search across every indexed note using rayon.
    pub fn search(&self, query: &str, match_case: bool, use_regex: bool) -> SearchOutcome {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return SearchOutcome {
                hits: Vec::new(),
                total_matches: 0,
                truncated: false,
                error: None,
            };
        }

        let compiled_regex = if use_regex {
            let pattern = if match_case {
                trimmed.to_string()
            } else {
                format!("(?i){trimmed}")
            };
            match regex::Regex::new(&pattern) {
                Ok(re) => Some(re),
                Err(_) => {
                    return SearchOutcome {
                        hits: Vec::new(),
                        total_matches: 0,
                        truncated: false,
                        error: Some("That isn’t a valid regular expression.".to_string()),
                    };
                }
            }
        } else {
            None
        };

        let needle = if match_case {
            trimmed.to_string()
        } else {
            trimmed.to_lowercase()
        };

        let mut hits: Vec<SearchHit> = self
            .texts
            .par_iter()
            .filter_map(|(path, text)| {
                let title = paths::stem(path).to_string();
                let title_matches = if let Some(re) = &compiled_regex {
                    re.is_match(&title)
                } else if match_case {
                    title.contains(&needle)
                } else {
                    title.to_lowercase().contains(&needle)
                };

                let mut line_matches = Vec::new();
                let mut match_count = 0usize;

                for (idx, line) in text.lines().enumerate() {
                    let ranges = find_line_ranges(line, &needle, match_case, compiled_regex.as_ref());
                    if !ranges.is_empty() {
                        match_count += ranges.len();
                        if line_matches.len() < 20 {
                            line_matches.push(LineMatch {
                                line: idx + 1,
                                text: line.to_string(),
                                ranges,
                            });
                        }
                    }
                }

                if match_count > 0 || title_matches {
                    Some(SearchHit {
                        path: path.clone(),
                        title,
                        match_count,
                        lines: line_matches,
                        title_matches,
                    })
                } else {
                    None
                }
            })
            .collect();

        hits.sort_by(|a, b| {
            b.title_matches
                .cmp(&a.title_matches)
                .then_with(|| b.match_count.cmp(&a.match_count))
                .then_with(|| paths::natural_cmp(&a.title, &b.title))
        });

        let total_matches: usize = hits.iter().map(|h| h.match_count.max(usize::from(h.title_matches))).sum();
        let truncated = hits.len() > 200;
        hits.truncate(200);

        SearchOutcome {
            hits,
            total_matches,
            truncated,
            error: None,
        }
    }
}

/// Finds UTF-16 code unit ranges matching the query on `line` (matching JS string indices).
fn find_line_ranges(line: &str, needle: &str, match_case: bool, re: Option<&regex::Regex>) -> Vec<SearchRange> {
    let mut ranges = Vec::new();
    if let Some(regex) = re {
        for m in regex.find_iter(line) {
            if m.start() == m.end() {
                continue;
            }
            let location = line[..m.start()].encode_utf16().count();
            let length = line[m.start()..m.end()].encode_utf16().count();
            ranges.push(SearchRange { location, length });
        }
        return ranges;
    }

    if needle.is_empty() {
        return ranges;
    }

    let haystack = if match_case {
        std::borrow::Cow::Borrowed(line)
    } else {
        std::borrow::Cow::Owned(line.to_lowercase())
    };
    let needle_utf16_len = needle.encode_utf16().count();
    let mut start = 0;
    while let Some(pos) = haystack[start..].find(needle) {
        let byte_idx = start + pos;
        let location = haystack[..byte_idx].encode_utf16().count();
        ranges.push(SearchRange {
            location,
            length: needle_utf16_len,
        });
        start = byte_idx + needle.len();
    }
    ranges
}
