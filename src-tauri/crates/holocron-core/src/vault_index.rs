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
pub struct RelatedNote {
    pub path: String,
    pub title: String,
    pub score: f64,
    pub shared_tags: Vec<String>,
    pub shared_links: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrokenLink {
    pub target: String,
    pub sources: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DuplicateTitle {
    pub title: String,
    pub paths: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VaultHealthCore {
    pub broken_links: Vec<BrokenLink>,
    pub orphans: Vec<String>,
    pub duplicate_titles: Vec<DuplicateTitle>,
    pub note_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HeadingHit {
    pub path: String,
    pub title: String,
    pub heading: String,
    pub level: u8,
    pub line: usize,
    pub indices: Vec<usize>,
    pub score: f64,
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
        // Check full basename first so filenames containing dots (e.g. "v0.2.0 Release Notes"
        // or "Node.js") aren't truncated by extension stripping before matching the note stem.
        let base_lower = paths::basename(&clean).to_ascii_lowercase();
        if let Some(hit) = self.by_stem.get(&base_lower).and_then(|v| v.first()) {
            return Some(hit.clone());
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

    /// 100% local offline related-notes finder combining distinctive-term TF-IDF/BM25,
    /// shared tags, and shared link neighborhood in `<5 ms`.
    pub fn related_notes(&self, target_path: &str, limit: usize) -> Vec<RelatedNote> {
        let Some(target_text) = self.texts.get(target_path) else {
            return Vec::new();
        };
        let target_info = self.notes.get(target_path);
        let target_tags: HashSet<String> = target_info
            .map(|i| i.tags.iter().map(|t| t.to_ascii_lowercase()).collect())
            .unwrap_or_default();
        let target_out: HashSet<String> = target_info
            .map(|i| {
                i.links
                    .iter()
                    .filter_map(|l| self.resolve_link(l))
                    .collect()
            })
            .unwrap_or_default();

        // Extract top distinctive terms (>=4 chars, non-stopwords) from title + headings + body.
        let mut term_weights: HashMap<String, f64> = HashMap::new();
        for tok in tokenize_terms(paths::stem(target_path)) {
            *term_weights.entry(tok).or_insert(0.0) += 3.0;
        }
        if let Some(info) = target_info {
            for h in &info.headings {
                for tok in tokenize_terms(&h.text) {
                    *term_weights.entry(tok).or_insert(0.0) += 2.0;
                }
            }
        }
        for tok in tokenize_terms(target_text) {
            *term_weights.entry(tok).or_insert(0.0) += 1.0;
        }

        let mut top_terms: Vec<(String, f64)> = term_weights.into_iter().collect();
        top_terms.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
        top_terms.truncate(18);

        let n_docs = self.notes.len().max(1) as f64;
        // Precompute document frequency for each selected query term via trigram candidates.
        let mut weighted_terms: Vec<(String, f64, Option<HashSet<&str>>)> = Vec::new();
        for (term, q_weight) in top_terms {
            let cands = self.trigram.candidate_paths(&[term.as_str()]);
            let df = cands.as_ref().map(|c| c.len()).unwrap_or(1).max(1) as f64;
            // Ignore ultra-common terms that appear in >85% of a large vault.
            if n_docs >= 10.0 && df / n_docs > 0.85 {
                continue;
            }
            let idf = ((n_docs - df + 0.5) / (df + 0.5) + 1.0).ln().max(0.1);
            weighted_terms.push((term, (1.0 + q_weight.ln()) * idf, cands));
        }

        let mut scored: Vec<RelatedNote> = self
            .notes
            .iter()
            .filter(|(p, _)| p.as_str() != target_path)
            .filter_map(|(path, info)| {
                let text_lower = self.texts.get(path).map(|t| t.to_ascii_lowercase()).unwrap_or_default();
                let title_lower = paths::stem(path).to_ascii_lowercase();
                let doc_len = TrigramIndex::doc_len_for_text(&text_lower);

                let mut score = 0.0f64;
                for (term, w, cands) in &weighted_terms {
                    if let Some(set) = cands {
                        if !set.contains(path.as_str()) {
                            continue;
                        }
                    }
                    let tf = text_lower.matches(term.as_str()).count()
                        + if title_lower.contains(term.as_str()) { 2 } else { 0 };
                    if tf > 0 {
                        score += w * self.trigram.bm25_score(doc_len, tf, 1);
                    }
                }

                let shared_tags: Vec<String> = info
                    .tags
                    .iter()
                    .filter(|t| target_tags.contains(&t.to_ascii_lowercase()))
                    .cloned()
                    .collect();
                score += (shared_tags.len() as f64) * 4.5;

                let shared_links = info
                    .links
                    .iter()
                    .filter_map(|l| self.resolve_link(l))
                    .filter(|r| target_out.contains(r))
                    .count();
                score += (shared_links as f64) * 3.0;

                if score <= 0.1 {
                    return None;
                }
                Some(RelatedNote {
                    path: path.clone(),
                    title: paths::stem(path).to_string(),
                    score,
                    shared_tags,
                    shared_links,
                })
            })
            .collect();

        scored.sort_by(|a, b| {
            b.score
                .partial_cmp(&a.score)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| paths::natural_cmp(&a.title, &b.title))
        });
        scored.truncate(limit.max(1));
        scored
    }

    /// Computes broken wikilinks, orphan notes, and duplicate titles across the vault.
    pub fn vault_health(&self) -> VaultHealthCore {
        let mut broken_map: HashMap<String, (String, Vec<String>)> = HashMap::new();
        let mut has_incoming: HashSet<String> = HashSet::new();
        let mut has_outgoing: HashSet<String> = HashSet::new();

        for (source, info) in &self.notes {
            for link in &info.links {
                match self.resolve_link(link) {
                    Some(resolved) => {
                        if resolved != *source {
                            has_outgoing.insert(source.clone());
                            has_incoming.insert(resolved);
                        }
                    }
                    None => {
                        let key = link.to_ascii_lowercase();
                        let entry = broken_map
                            .entry(key)
                            .or_insert_with(|| (link.clone(), Vec::new()));
                        if !entry.1.contains(source) {
                            entry.1.push(source.clone());
                        }
                    }
                }
            }
        }

        let mut broken_links: Vec<BrokenLink> = broken_map
            .into_values()
            .map(|(target, mut sources)| {
                sources.sort_by(|a, b| paths::natural_cmp(a, b));
                BrokenLink { target, sources }
            })
            .collect();
        broken_links.sort_by(|a, b| {
            b.sources
                .len()
                .cmp(&a.sources.len())
                .then_with(|| paths::natural_cmp(&a.target, &b.target))
        });

        let mut orphans: Vec<String> = self
            .notes
            .keys()
            .filter(|p| !has_incoming.contains(*p) && !has_outgoing.contains(*p))
            .cloned()
            .collect();
        orphans.sort_by(|a, b| paths::natural_cmp(a, b));

        let mut duplicate_titles: Vec<DuplicateTitle> = self
            .by_stem
            .values()
            .filter(|paths| paths.len() > 1)
            .map(|paths| {
                let mut sorted = paths.clone();
                sorted.sort_by(|a, b| paths::natural_cmp(a, b));
                let title = paths::stem(&sorted[0]).to_string();
                DuplicateTitle { title, paths: sorted }
            })
            .collect();
        duplicate_titles.sort_by(|a, b| paths::natural_cmp(&a.title, &b.title));

        VaultHealthCore {
            broken_links,
            orphans,
            duplicate_titles,
            note_count: self.notes.len(),
        }
    }

    /// Fuzzy-searches headings across every note in the vault (for Quick Open `##query`).
    pub fn search_headings(&self, query: &str, limit: usize) -> Vec<HeadingHit> {
        let q = query.trim();
        let mut hits = Vec::new();
        for (path, info) in &self.notes {
            let title = paths::stem(path).to_string();
            for h in &info.headings {
                if q.is_empty() {
                    hits.push(HeadingHit {
                        path: path.clone(),
                        title: title.clone(),
                        heading: h.text.clone(),
                        level: h.level,
                        line: h.line,
                        indices: Vec::new(),
                        score: -(h.level as f64),
                    });
                } else if let Some(m) = crate::quick_open::fuzzy_match(q, &h.text) {
                    hits.push(HeadingHit {
                        path: path.clone(),
                        title: title.clone(),
                        heading: h.text.clone(),
                        level: h.level,
                        line: h.line,
                        indices: m.indices,
                        score: m.score + (7.0 - (h.level as f64).min(6.0)),
                    });
                }
            }
        }
        hits.sort_by(|a, b| {
            b.score
                .partial_cmp(&a.score)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| paths::natural_cmp(&a.title, &b.title))
                .then_with(|| a.line.cmp(&b.line))
        });
        hits.truncate(limit.max(1));
        hits
    }
}

fn tokenize_terms(text: &str) -> Vec<String> {
    const STOP: &[&str] = &[
        "this", "that", "with", "from", "have", "were", "been", "they", "them", "their", "there",
        "what", "when", "where", "which", "while", "about", "into", "over", "under", "your", "more",
        "some", "such", "than", "then", "will", "would", "could", "should", "also", "just", "like",
        "only", "each", "other", "make", "made", "note", "notes", "file", "files", "http", "https",
        "true", "false", "null", "none",
    ];
    text.split(|c: char| !c.is_alphanumeric() && c != '_')
        .map(|w| w.to_ascii_lowercase())
        .filter(|w| w.len() >= 4 && !w.chars().all(|c| c.is_ascii_digit()) && !STOP.contains(&w.as_str()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_links_with_dots_in_filename_and_computes_health_and_related() {
        let mut idx = VaultIndex::default();
        let all = vec![
            "Welcome.md".to_string(),
            "Projects/v0.2.0 Release Notes.md".to_string(),
            "Tech/Rust Search.md".to_string(),
            "Tech/Trigram BM25.md".to_string(),
            "Orphan.md".to_string(),
            "Dup/Guide.md".to_string(),
            "Other/Guide.md".to_string(),
        ];
        idx.rebuild_from_texts(
            &all,
            vec![
                ("Welcome.md".into(), "# Welcome\nSee [[v0.2.0 Release Notes]] and [[Missing Page]]".into()),
                ("Projects/v0.2.0 Release Notes.md".into(), "# Release\nBack to [[Welcome]] #rust".into()),
                ("Tech/Rust Search.md".into(), "# Rust Search\nTrigram inverted index and BM25 ranking #rust #search".into()),
                ("Tech/Trigram BM25.md".into(), "# Trigram BM25\nFast trigram posting lists with BM25 scoring #rust #search".into()),
                ("Orphan.md".into(), "# Lonely\nNo links here".into()),
                ("Dup/Guide.md".into(), "# Guide\nLinks to [[Welcome]]".into()),
                ("Other/Guide.md".into(), "# Guide\nLinks to [[Welcome]]".into()),
            ],
        );

        assert_eq!(
            idx.resolve_link("v0.2.0 Release Notes").as_deref(),
            Some("Projects/v0.2.0 Release Notes.md")
        );

        let related = idx.related_notes("Tech/Rust Search.md", 5);
        assert_eq!(related.first().map(|r| r.path.as_str()), Some("Tech/Trigram BM25.md"));

        let health = idx.vault_health();
        assert_eq!(health.broken_links.len(), 1);
        assert_eq!(health.broken_links[0].target, "Missing Page");
        assert!(health.orphans.contains(&"Orphan.md".to_string()));
        assert_eq!(health.duplicate_titles.len(), 1);
        assert_eq!(health.duplicate_titles[0].title, "Guide");

        let headings = idx.search_headings("trigram", 10);
        assert_eq!(headings.first().map(|h| h.path.as_str()), Some("Tech/Trigram BM25.md"));
    }
}


