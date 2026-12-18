//! Quick Open fuzzy matching and ranking, mirroring `src/core/quickOpen.ts`.

use std::collections::{HashMap, HashSet};
use serde::{Deserialize, Serialize};
use crate::paths;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum QuickOpenField {
    Title,
    Alias { alias: String },
    Path,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuickOpenHit {
    pub path: String,
    pub field: QuickOpenField,
    pub indices: Vec<usize>,
    pub score: f64,
}

pub struct QuickOpenInput<'a> {
    pub path: &'a str,
    pub aliases: &'a [String],
    pub tags: &'a [String],
}

pub struct FuzzyMatch {
    pub score: f64,
    pub indices: Vec<usize>,
}

/// Subsequence fuzzy matcher scoring word-boundary, camelCase, consecutive, and prefix matches.
pub fn fuzzy_match(query: &str, candidate: &str) -> Option<FuzzyMatch> {
    let needle: Vec<char> = query
        .chars()
        .filter(|c| !c.is_whitespace())
        .flat_map(|c| c.to_lowercase())
        .collect();
    if needle.is_empty() {
        return Some(FuzzyMatch {
            score: 0.0,
            indices: Vec::new(),
        });
    }

    let cand_chars: Vec<char> = candidate.chars().collect();
    let cand_lower: Vec<char> = cand_chars
        .iter()
        .map(|c| c.to_lowercase().next().unwrap_or(*c))
        .collect();

    let n = needle.len();
    let m = cand_lower.len();
    if n > m {
        return None;
    }

    // Quick subsequence check.
    let mut qi = 0;
    for &c in &cand_lower {
        if c == needle[qi] {
            qi += 1;
            if qi == n {
                break;
            }
        }
    }
    if qi < n {
        return None;
    }

    // DP for optimal match alignment.
    let neg_inf = -1e12_f64;
    let mut best = vec![neg_inf; n * m];
    let mut prev = vec![-1_i32; n * m];

    for j in 0..m {
        if cand_lower[j] == needle[0] {
            let mut s = 10.0;
            if j == 0 {
                s += 18.0;
            } else if is_boundary(&cand_chars, j) {
                s += 14.0;
            }
            s -= (j as f64) * 0.5;
            best[j] = s;
        }
    }

    for i in 1..n {
        let mut best_prev = neg_inf;
        let mut best_prev_idx = -1_i32;
        for j in i..m {
            let pj = j - 1;
            let cand_prev = best[(i - 1) * m + pj];
            if cand_prev > best_prev {
                best_prev = cand_prev;
                best_prev_idx = pj as i32;
            }
            if cand_lower[j] == needle[i] && best_prev > neg_inf / 2.0 {
                // Compare extending directly from (i-1, j-1) vs jumping from best_prev.
                let consec = best[(i - 1) * m + pj];
                let (base, from_idx) = if consec > neg_inf / 2.0 && consec + 15.0 >= best_prev - ((j as i32 - best_prev_idx - 1) as f64) * 0.5 {
                    (consec + 15.0, pj as i32)
                } else {
                    (best_prev - ((j as i32 - best_prev_idx - 1) as f64) * 0.5, best_prev_idx)
                };
                let mut s = base + 10.0;
                if is_boundary(&cand_chars, j) {
                    s += 12.0;
                }
                best[i * m + j] = s;
                prev[i * m + j] = from_idx;
            }
        }
    }

    let mut end_j = None;
    let mut best_score = neg_inf;
    for j in (n - 1)..m {
        let s = best[(n - 1) * m + j];
        if s > best_score {
            best_score = s;
            end_j = Some(j);
        }
    }
    let mut cur_j = end_j?;
    let mut indices = vec![0usize; n];
    for i in (0..n).rev() {
        indices[i] = cur_j;
        if i > 0 {
            let p = prev[i * m + cur_j];
            if p < 0 {
                return None;
            }
            cur_j = p as usize;
        }
    }

    // Slight preference for shorter titles.
    best_score -= (m as f64) * 0.1;

    Some(FuzzyMatch {
        score: best_score,
        indices,
    })
}

fn is_boundary(chars: &[char], idx: usize) -> bool {
    if idx == 0 {
        return true;
    }
    let prev = chars[idx - 1];
    let cur = chars[idx];
    !prev.is_alphanumeric() || (prev.is_lowercase() && cur.is_uppercase())
}

pub fn quick_open_search(
    notes: &[QuickOpenInput<'_>],
    recent: &[String],
    query: &str,
    limit: usize,
) -> Vec<QuickOpenHit> {
    let mut recent_bonus: HashMap<&str, f64> = HashMap::new();
    for (i, p) in recent.iter().enumerate() {
        let bonus = (20_i32 - (i as i32) * 2).max(0) as f64;
        if bonus > 0.0 {
            recent_bonus.entry(p.as_str()).or_insert(bonus);
        }
    }
    let recency = |p: &str| *recent_bonus.get(p).unwrap_or(&0.0);

    let trimmed = query.trim();
    if trimmed.is_empty() {
        let known: HashSet<&str> = notes.iter().map(|n| n.path).collect();
        return recent
            .iter()
            .filter(|p| known.contains(p.as_str()))
            .take(limit)
            .map(|p| QuickOpenHit {
                path: p.clone(),
                field: QuickOpenField::Title,
                indices: Vec::new(),
                score: 0.0,
            })
            .collect();
    }

    if let Some(tag_q) = trimmed.strip_prefix('#') {
        let tag_lower = tag_q.to_ascii_lowercase();
        let prefix = format!("{tag_lower}/");
        let mut hits: Vec<QuickOpenHit> = notes
            .iter()
            .filter(|n| {
                n.tags.iter().any(|t| {
                    let tl = t.to_ascii_lowercase();
                    tag_lower.is_empty() || tl == tag_lower || tl.starts_with(&prefix)
                })
            })
            .map(|n| QuickOpenHit {
                path: n.path.to_string(),
                field: QuickOpenField::Title,
                indices: Vec::new(),
                score: recency(n.path),
            })
            .collect();
        hits.sort_by(rank_hits);
        hits.truncate(limit);
        return hits;
    }

    let mut hits = Vec::new();
    for note in notes {
        let mut winner: Option<QuickOpenHit> = None;
        if let Some(m) = fuzzy_match(trimmed, paths::stem(note.path)) {
            winner = Some(QuickOpenHit {
                path: note.path.to_string(),
                field: QuickOpenField::Title,
                indices: m.indices,
                score: m.score + 40.0,
            });
        }
        for alias in note.aliases {
            if let Some(m) = fuzzy_match(trimmed, alias) {
                let score = m.score + 20.0;
                if winner.as_ref().is_none_or(|w| score > w.score) {
                    winner = Some(QuickOpenHit {
                        path: note.path.to_string(),
                        field: QuickOpenField::Alias { alias: alias.clone() },
                        indices: m.indices,
                        score,
                    });
                }
            }
        }
        if winner.is_none() {
            if let Some(m) = fuzzy_match(trimmed, paths::without_extension(note.path)) {
                winner = Some(QuickOpenHit {
                    path: note.path.to_string(),
                    field: QuickOpenField::Path,
                    indices: m.indices,
                    score: m.score,
                });
            }
        }
        if let Some(mut w) = winner {
            w.score += recency(note.path);
            hits.push(w);
        }
    }

    hits.sort_by(rank_hits);
    hits.truncate(limit);
    hits
}

fn rank_hits(a: &QuickOpenHit, b: &QuickOpenHit) -> std::cmp::Ordering {
    b.score
        .partial_cmp(&a.score)
        .unwrap_or(std::cmp::Ordering::Equal)
        .then_with(|| paths::natural_cmp(&a.path, &b.path))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranks_title_matches_and_tag_queries() {
        let aliases = vec!["Crystal Guide".to_string()];
        let tags = vec!["lore/kyber".to_string()];
        let notes = vec![
            QuickOpenInput { path: "Lore/Kyber.md", aliases: &aliases, tags: &tags },
            QuickOpenInput { path: "Daily/2026-12-18.md", aliases: &[], tags: &[] },
        ];
        let hits = quick_open_search(&notes, &[], "kyb", 10);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].path, "Lore/Kyber.md");
        assert_eq!(hits[0].indices, vec![0, 1, 2]);

        let tag_hits = quick_open_search(&notes, &[], "#lore", 10);
        assert_eq!(tag_hits.len(), 1);
        assert_eq!(tag_hits[0].path, "Lore/Kyber.md");
    }
}
