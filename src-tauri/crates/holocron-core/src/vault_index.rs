//! In-memory vault index: parsed metadata, inverted backlinks, tags, properties,
//! graph data, tasks, and parallel full-text search.

use std::collections::{HashMap, HashSet};

use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use crate::note_parser::{self, NoteInfo, Task};
use crate::paths;
use crate::trigram::TrigramIndex;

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
    /// Extracted searchable text from vault PDFs and OCR'd images (attachment path -> text).
    pub attachment_texts: HashMap<String, String>,
    /// Fast trigram inverted index + BM25 doc length stats across notes and attachments.
    pub trigram: TrigramIndex,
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
        self.rebuild_trigram();
        self.revision += 1;
    }

    pub fn update_note(&mut self, path: &str, text: String, all_paths: &[String]) {
        let info = note_parser::parse(&text);
        self.texts.insert(path.to_string(), text);
        self.notes.insert(path.to_string(), info);
        self.rebuild_resolver(all_paths);
        self.rebuild_trigram();
        self.revision += 1;
    }

    pub fn remove_note(&mut self, path: &str, all_paths: &[String]) {
        self.texts.remove(path);
        self.notes.remove(path);
        self.rebuild_resolver(all_paths);
        self.rebuild_trigram();
        self.revision += 1;
    }

    pub fn set_attachment_texts(&mut self, extracted: HashMap<String, String>) {
        self.attachment_texts = extracted;
        self.rebuild_trigram();
        self.revision += 1;
    }

    pub fn rebuild_trigram(&mut self) {
        let iter = self
            .texts
            .iter()
            .chain(self.attachment_texts.iter())
            .map(|(p, t)| (p.as_str(), t.as_str()));
        self.trigram = TrigramIndex::build(iter);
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

    pub fn rebuild_from_cached(
        &mut self,
        all_paths: &[String],
        cached: Vec<(String, String, NoteInfo)>,
        fresh: Vec<(String, String)>,
    ) {
        let parsed: Vec<(String, String, NoteInfo)> = fresh
            .into_par_iter()
            .map(|(path, text)| {
                let info = note_parser::parse(&text);
                (path, text, info)
            })
            .collect();

        self.notes.clear();
        self.texts.clear();
        for (path, text, info) in cached.into_iter().chain(parsed) {
            self.texts.insert(path.clone(), text);
            self.notes.insert(path, info);
        }
        self.rebuild_resolver(all_paths);
        self.rebuild_trigram();
        self.revision += 1;
    }

    pub fn mentions(&self, target_path: &str) -> Vec<crate::mentions::Mention> {
        let mut terms = vec![paths::stem(target_path).to_string()];
        if let Some(info) = self.notes.get(target_path) {
            terms.extend(info.aliases.clone());
        }
        let mut hits: Vec<crate::mentions::Mention> = self
            .texts
            .par_iter()
            .filter(|(p, _)| p.as_str() != target_path)
            .flat_map(|(p, text)| crate::mentions::find_mentions_in_note(p, text, &terms))
            .collect();
        hits.sort_by(|a, b| paths::natural_cmp(&a.title, &b.title).then_with(|| a.line.cmp(&b.line)));
        hits
    }

    pub fn notes_tagged_with(&self, tag: &str) -> Vec<String> {
        let want = tag.trim().trim_start_matches('#').to_ascii_lowercase();
        let prefix = format!("{want}/");
        let mut out: Vec<String> = self
            .notes
            .iter()
            .filter(|(_, info)| {
                info.tags.iter().any(|t| {
                    let tl = t.to_ascii_lowercase();
                    tl == want || tl.starts_with(&prefix)
                })
            })
            .map(|(p, _)| p.clone())
            .collect();
        out.sort_by(|a, b| paths::natural_cmp(a, b));
        out
    }

    pub fn all_tasks_filtered(&self, include_done: bool, tag: Option<&str>) -> Vec<NoteTasks> {
        let tag_lower = tag.map(|t| t.trim().trim_start_matches('#').to_ascii_lowercase());
        let tag_prefix = tag_lower.as_ref().map(|t| format!("{t}/"));
        let mut list: Vec<NoteTasks> = self
            .notes
            .iter()
            .filter_map(|(path, info)| {
                if info.tasks.is_empty() {
                    return None;
                }
                if let Some(want) = &tag_lower {
                    let has_tag = info.tags.iter().any(|t| {
                        let tl = t.to_ascii_lowercase();
                        tl == *want || tag_prefix.as_ref().is_some_and(|p| tl.starts_with(p))
                    });
                    if !has_tag {
                        return None;
                    }
                }
                let open = info.tasks.iter().filter(|t| !t.done).count();
                let total = info.tasks.len();
                let tasks: Vec<Task> = info
                    .tasks
                    .iter()
                    .filter(|t| include_done || !t.done)
                    .cloned()
                    .collect();
                if tasks.is_empty() {
                    return None;
                }
                Some(NoteTasks {
                    path: path.clone(),
                    title: paths::stem(path).to_string(),
                    tasks,
                    open,
                    total,
                })
            })
            .collect();
        list.sort_by(|a, b| paths::natural_cmp(&a.path, &b.path));
        list
    }

    /// Parallel full-text search across notes + extracted PDF/OCR attachment text,
    /// using trigram pre-filtering and BM25 relevance ranking.
    pub fn search(&self, query: &str, match_case: bool, use_regex: bool, max_lines: usize) -> SearchOutcome {
        let slice: Vec<(String, &String, Option<&NoteInfo>)> = self
            .texts
            .iter()
            .map(|(p, t)| (p.clone(), t, self.notes.get(p)))
            .chain(self.attachment_texts.iter().map(|(p, t)| (p.clone(), t, None)))
            .collect();
        crate::vault_search::run_search_ranked(&slice, Some(&self.trigram), query, match_case, use_regex, max_lines)
    }
}


