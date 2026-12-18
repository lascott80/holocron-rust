//! Trigram inverted index + BM25 scoring for sub-millisecond search on 50k+ notes.

use std::collections::{HashMap, HashSet};

/// Lightweight in-memory trigram inverted index over lowercase note & attachment texts.
#[derive(Debug, Clone, Default)]
pub struct TrigramIndex {
    /// 3-byte ASCII/UTF-8 trigram -> sorted list of doc ids containing it.
    postings: HashMap<[u8; 3], Vec<u32>>,
    /// Doc id -> vault path.
    doc_paths: Vec<String>,
    avg_doc_len: f64,
}

impl TrigramIndex {
    pub fn build<'a, I>(docs: I) -> Self
    where
        I: IntoIterator<Item = (&'a str, &'a str)>,
    {
        let mut postings: HashMap<[u8; 3], Vec<u32>> = HashMap::new();
        let mut doc_paths = Vec::new();
        let mut total_len = 0.0f64;

        for (idx, (path, text)) in docs.into_iter().enumerate() {
            let doc_id = idx as u32;
            doc_paths.push(path.to_string());
            let word_count = text.split_whitespace().count().max(1) as f64;
            total_len += word_count;

            let mut seen_tris: HashSet<[u8; 3]> = HashSet::new();
            // Index both path/stem and body text in lowercase.
            for chunk in [path.to_lowercase(), text.to_lowercase()] {
                let bytes = chunk.as_bytes();
                if bytes.len() >= 3 {
                    for win in bytes.windows(3) {
                        let tri = [win[0], win[1], win[2]];
                        if seen_tris.insert(tri) {
                            postings.entry(tri).or_default().push(doc_id);
                        }
                    }
                }
            }
        }

        let avg_doc_len = if doc_paths.is_empty() {
            1.0
        } else {
            (total_len / doc_paths.len() as f64).max(1.0)
        };

        Self {
            postings,
            doc_paths,
            avg_doc_len,
        }
    }

    /// Returns candidate vault paths that contain EVERY trigram of every required term,
    /// or `None` if no term is >= 3 bytes (caller falls back to full scan).
    pub fn candidate_paths(&self, required_terms: &[&str]) -> Option<HashSet<&str>> {
        let mut lists: Vec<&[u32]> = Vec::new();
        for term in required_terms {
            let lower = term.to_lowercase();
            let bytes = lower.as_bytes();
            if bytes.len() < 3 {
                continue;
            }
            for win in bytes.windows(3) {
                let tri = [win[0], win[1], win[2]];
                match self.postings.get(&tri) {
                    Some(list) => lists.push(list.as_slice()),
                    None => return Some(HashSet::new()), // Trigram absent => 0 matches guaranteed!
                }
            }
        }
        if lists.is_empty() {
            return None;
        }
        // Intersect smallest posting lists first for O(min list) speed.
        lists.sort_by_key(|l| l.len());
        let mut acc: Vec<u32> = lists[0].to_vec();
        for list in &lists[1..] {
            acc = intersect_sorted(&acc, list);
            if acc.is_empty() {
                return Some(HashSet::new());
            }
        }
        Some(acc.into_iter().map(|id| self.doc_paths[id as usize].as_str()).collect())
    }

    /// Computes a BM25 relevance score for a matched document given match count and document length.
    pub fn bm25_score(&self, doc_len_words: f64, tf: usize, doc_freq: usize) -> f64 {
        let n = self.doc_paths.len().max(1) as f64;
        let df = doc_freq.max(1) as f64;
        let idf = ((n - df + 0.5) / (df + 0.5) + 1.0).ln();
        let k1 = 1.5;
        let b = 0.75;
        let f = tf as f64;
        let denom = f + k1 * (1.0 - b + b * (doc_len_words / self.avg_doc_len));
        idf * (f * (k1 + 1.0)) / denom.max(0.001)
    }

    pub fn doc_len_for_text(text: &str) -> f64 {
        text.split_whitespace().count().max(1) as f64
    }
}

fn intersect_sorted(a: &[u32], b: &[u32]) -> Vec<u32> {
    let mut out = Vec::with_capacity(a.len().min(b.len()));
    let mut i = 0;
    let mut j = 0;
    while i < a.len() && j < b.len() {
        if a[i] == b[j] {
            out.push(a[i]);
            i += 1;
            j += 1;
        } else if a[i] < b[j] {
            i += 1;
        } else {
            j += 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trigram_filters_candidates_and_computes_bm25() {
        let idx = TrigramIndex::build([
            ("Lore/Kyber.md", "Kyber crystals power lightsabers on Ilum."),
            ("Tech/Droid.md", "Astromech droids repair starships."),
            ("Daily/2026-12-18.md", "Quick note about rust and tauri."),
        ]);

        let cands = idx.candidate_paths(&["lightsaber"]).unwrap();
        assert_eq!(cands.len(), 1);
        assert!(cands.contains("Lore/Kyber.md"));

        let empty = idx.candidate_paths(&["nonexistentterm"]).unwrap();
        assert!(empty.is_empty());

        let high = idx.bm25_score(10.0, 4, 1);
        let low = idx.bm25_score(500.0, 1, 1);
        assert!(high > low);
    }
}
