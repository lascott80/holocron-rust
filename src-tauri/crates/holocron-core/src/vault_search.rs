//! Obsidian-style vault search engine supporting `tag:`, `path:`, `file:`,
//! `"exact phrase"`, `-exclude`, `OR`, `task:` / `task-todo:` / `task-done:`,
//! `content:`, `[key]` / `[key:value]`, and regex mode.

use rayon::prelude::*;
use crate::note_parser::NoteInfo;
use crate::paths;
use crate::trigram::TrigramIndex;
use crate::vault_index::{LineMatch, SearchHit, SearchOutcome, SearchRange};

#[derive(Debug, Clone)]
enum Token {
    Term(String),
    Content(String),
    Tag(String),
    Path(String),
    File(String),
    DocType(String),
    Property(String, Option<String>),
    Task(TaskFilter, Option<String>),
    Exclude(Box<Token>),
}

#[derive(Debug, Clone, Copy)]
enum TaskFilter {
    Any,
    Todo,
    Done,
}

/// Searches all indexed notes in parallel with Obsidian-style query syntax.
pub fn run_search(
    notes: &[(String, &String, Option<&NoteInfo>)],
    query: &str,
    match_case: bool,
    use_regex: bool,
    max_lines: usize,
) -> SearchOutcome {
    run_search_ranked(notes, None, query, match_case, use_regex, max_lines)
}

/// Searches notes + attachments using optional trigram pre-filtering and BM25 ranking.
pub fn run_search_ranked(
    notes: &[(String, &String, Option<&NoteInfo>)],
    trigram: Option<&TrigramIndex>,
    query: &str,
    match_case: bool,
    use_regex: bool,
    max_lines: usize,
) -> SearchOutcome {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return SearchOutcome {
            hits: Vec::new(),
            total_matches: 0,
            truncated: false,
            error: None,
        };
    }

    if use_regex {
        let pattern = if match_case {
            trimmed.to_string()
        } else {
            format!("(?i){trimmed}")
        };
        let re = match regex::Regex::new(&pattern) {
            Ok(r) => r,
            Err(_) => {
                return SearchOutcome {
                    hits: Vec::new(),
                    total_matches: 0,
                    truncated: false,
                    error: Some("That isn’t a valid regular expression.".to_string()),
                };
            }
        };
        return run_regex_search(notes, &re, max_lines);
    }

    // Split top-level OR branches.
    let branches: Vec<Vec<Token>> = split_or_branches(trimmed)
        .into_iter()
        .map(|b| tokenize_branch(&b))
        .filter(|toks| !toks.is_empty())
        .collect();

    if branches.is_empty() {
        return SearchOutcome {
            hits: Vec::new(),
            total_matches: 0,
            truncated: false,
            error: None,
        };
    }

    // When there's a single AND-branch with plain terms >= 3 chars, pre-filter via trigram index!
    let prefilter = if branches.len() == 1 {
        if let Some(tri) = trigram {
            let terms: Vec<&str> = branches[0]
                .iter()
                .filter_map(|t| match t {
                    Token::Term(s) | Token::Content(s) if s.len() >= 3 => Some(s.as_str()),
                    _ => None,
                })
                .collect();
            if !terms.is_empty() {
                tri.candidate_paths(&terms)
            } else {
                None
            }
        } else {
            None
        }
    } else {
        None
    };

    let mut scored_hits: Vec<(f64, SearchHit)> = notes
        .par_iter()
        .filter(|(path, _, _)| match &prefilter {
            Some(set) => set.contains(path.as_str()),
            None => true,
        })
        .filter_map(|(path, text, info)| {
            let mut highlight_terms: Vec<String> = Vec::new();
            let mut matched_branch = false;
            for branch in &branches {
                if branch.iter().all(|tok| token_matches(tok, path, text, *info, match_case)) {
                    matched_branch = true;
                    collect_highlight_terms(branch, &mut highlight_terms);
                }
            }
            if !matched_branch {
                return None;
            }

            let title = paths::stem(path).to_string();
            let title_matches = !highlight_terms.is_empty()
                && highlight_terms.iter().all(|t| contains_str(&title, t, match_case));

            let mut line_matches = Vec::new();
            let mut match_count = 0usize;

            if !highlight_terms.is_empty() {
                for (idx, line) in text.lines().enumerate() {
                    let ranges = find_multi_ranges(line, &highlight_terms, match_case);
                    if !ranges.is_empty() {
                        match_count += ranges.len();
                        if line_matches.len() < max_lines {
                            line_matches.push(LineMatch {
                                line: idx + 1,
                                text: line.to_string(),
                                ranges,
                            });
                        }
                    }
                }
            } else if let Some(note_info) = info {
                for branch in &branches {
                    for tok in branch {
                        if let Token::Task(kind, _) = tok {
                            for task in &note_info.tasks {
                                let ok = match kind {
                                    TaskFilter::Any => true,
                                    TaskFilter::Todo => !task.done,
                                    TaskFilter::Done => task.done,
                                };
                                if ok {
                                    match_count += 1;
                                    if line_matches.len() < max_lines {
                                        if let Some(l) = text.lines().nth(task.line.saturating_sub(1)) {
                                            line_matches.push(LineMatch {
                                                line: task.line,
                                                text: l.to_string(),
                                                ranges: Vec::new(),
                                            });
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }

            let count = match_count.max(usize::from(title_matches));
            let bm25 = match trigram {
                Some(tri) => tri.bm25_score(TrigramIndex::doc_len_for_text(text), count, 1),
                None => count as f64,
            };
            let score = bm25 + if title_matches { 10.0 } else { 0.0 };

            Some((
                score,
                SearchHit {
                    path: path.clone(),
                    title,
                    match_count: count,
                    lines: line_matches,
                    title_matches,
                },
            ))
        })
        .collect();

    scored_hits.sort_by(|(sa, a), (sb, b)| {
        sb.partial_cmp(sa)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| paths::natural_cmp(&a.title, &b.title))
    });

    let mut hits: Vec<SearchHit> = scored_hits.into_iter().map(|(_, h)| h).collect();

    let total_matches: usize = hits.iter().map(|h| h.match_count.max(1)).sum();
    let truncated = hits.len() > 200;
    hits.truncate(200);

    SearchOutcome {
        hits,
        total_matches,
        truncated,
        error: None,
    }
}

fn run_regex_search(
    notes: &[(String, &String, Option<&NoteInfo>)],
    re: &regex::Regex,
    max_lines: usize,
) -> SearchOutcome {
    let mut hits: Vec<SearchHit> = notes
        .par_iter()
        .filter_map(|(path, text, _)| {
            let title = paths::stem(path).to_string();
            let title_matches = re.is_match(&title);
            let mut line_matches = Vec::new();
            let mut match_count = 0usize;

            for (idx, line) in text.lines().enumerate() {
                let mut ranges = Vec::new();
                for m in re.find_iter(line) {
                    if m.start() < m.end() {
                        ranges.push(SearchRange {
                            location: line[..m.start()].encode_utf16().count(),
                            length: line[m.start()..m.end()].encode_utf16().count(),
                        });
                    }
                }
                if !ranges.is_empty() {
                    match_count += ranges.len();
                    if line_matches.len() < max_lines {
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

    let total_matches: usize = hits.iter().map(|h| h.match_count.max(1)).sum();
    let truncated = hits.len() > 200;
    hits.truncate(200);

    SearchOutcome {
        hits,
        total_matches,
        truncated,
        error: None,
    }
}

fn split_or_branches(query: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    let chars: Vec<char> = query.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '"' {
            in_quotes = !in_quotes;
            cur.push('"');
            i += 1;
            continue;
        }
        if !in_quotes
            && i + 4 <= chars.len()
            && chars[i].is_whitespace()
            && chars[i + 1] == 'O'
            && chars[i + 2] == 'R'
            && chars[i + 3].is_whitespace()
        {
            parts.push(cur.trim().to_string());
            cur.clear();
            i += 4;
            continue;
        }
        cur.push(chars[i]);
        i += 1;
    }
    if !cur.trim().is_empty() {
        parts.push(cur.trim().to_string());
    }
    parts
}

fn tokenize_branch(branch: &str) -> Vec<Token> {
    let mut raw_tokens = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    let mut in_brackets = false;
    for ch in branch.chars() {
        if ch == '"' && !in_brackets {
            in_quotes = !in_quotes;
            cur.push(ch);
        } else if ch == '[' && !in_quotes {
            in_brackets = true;
            cur.push(ch);
        } else if ch == ']' && !in_quotes {
            in_brackets = false;
            cur.push(ch);
        } else if ch.is_whitespace() && !in_quotes && !in_brackets {
            if !cur.is_empty() {
                raw_tokens.push(std::mem::take(&mut cur));
            }
        } else {
            cur.push(ch);
        }
    }
    if !cur.is_empty() {
        raw_tokens.push(cur);
    }

    raw_tokens.into_iter().filter_map(|t| parse_token(&t)).collect()
}

fn parse_token(raw: &str) -> Option<Token> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    if let Some(rest) = s.strip_prefix('-') {
        if !rest.is_empty() {
            return parse_token(rest).map(|inner| Token::Exclude(Box::new(inner)));
        }
    }
    if s.starts_with('[') && s.ends_with(']') && s.len() >= 3 {
        let inner = &s[1..s.len() - 1];
        return match inner.split_once(':') {
            Some((k, v)) => Some(Token::Property(
                k.trim().to_string(),
                Some(unquote(v.trim())),
            )),
            None => Some(Token::Property(inner.trim().to_string(), None)),
        };
    }
    if let Some((prefix, val)) = s.split_once(':') {
        let v = unquote(val);
        match prefix.to_ascii_lowercase().as_str() {
            "tag" => return Some(Token::Tag(v.trim_start_matches('#').to_string())),
            "path" => return Some(Token::Path(v)),
            "file" => return Some(Token::File(v)),
            "type" => return Some(Token::DocType(v.to_ascii_lowercase())),
            "content" => return Some(Token::Content(v)),
            "task" => return Some(Token::Task(TaskFilter::Any, if v.is_empty() { None } else { Some(v) })),
            "task-todo" => return Some(Token::Task(TaskFilter::Todo, if v.is_empty() { None } else { Some(v) })),
            "task-done" => return Some(Token::Task(TaskFilter::Done, if v.is_empty() { None } else { Some(v) })),
            _ => {}
        }
    }
    Some(Token::Term(unquote(s)))
}

fn unquote(s: &str) -> String {
    if s.len() >= 2 && s.starts_with('"') && s.ends_with('"') {
        s[1..s.len() - 1].to_string()
    } else {
        s.to_string()
    }
}

fn token_matches(tok: &Token, path: &str, text: &str, info: Option<&NoteInfo>, match_case: bool) -> bool {
    match tok {
        Token::Exclude(inner) => !token_matches(inner, path, text, info, match_case),
        Token::Term(t) => contains_str(paths::stem(path), t, match_case) || contains_str(text, t, match_case),
        Token::Content(t) => contains_str(text, t, match_case),
        Token::Path(p) => contains_str(path, p, match_case),
        Token::File(f) => contains_str(paths::basename(path), f, match_case),
        Token::DocType(kind) => {
            let ext = path.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
            let is_pdf = ext == "pdf";
            let is_img = matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "bmp" | "tif" | "tiff" | "avif");
            let is_note = paths::is_note(path);
            match kind.as_str() {
                "pdf" => is_pdf,
                "image" | "img" | "screenshot" => is_img,
                "media" | "attachment" => is_pdf || is_img,
                "note" | "md" | "markdown" => is_note,
                other => ext == other,
            }
        }
        Token::Tag(tag) => {
            let want = tag.to_ascii_lowercase();
            let prefix = format!("{want}/");
            info.is_some_and(|i| {
                i.tags.iter().any(|t| {
                    let tl = t.to_ascii_lowercase();
                    want.is_empty() || tl == want || tl.starts_with(&prefix)
                })
            })
        }
        Token::Property(key, val) => info.is_some_and(|i| {
            i.properties.iter().any(|p| {
                p.key.eq_ignore_ascii_case(key)
                    && match val {
                        None => true,
                        Some(v) => p.values.iter().any(|pv| contains_str(pv, v, match_case)),
                    }
            })
        }),
        Token::Task(kind, sub) => info.is_some_and(|i| {
            i.tasks.iter().any(|t| {
                let status_ok = match kind {
                    TaskFilter::Any => true,
                    TaskFilter::Todo => !t.done,
                    TaskFilter::Done => t.done,
                };
                status_ok
                    && match sub {
                        None => true,
                        Some(s) => contains_str(&t.text, s, match_case),
                    }
            })
        }),
    }
}

fn collect_highlight_terms(branch: &[Token], out: &mut Vec<String>) {
    for tok in branch {
        match tok {
            Token::Term(t) | Token::Content(t) => {
                if !t.is_empty() && !out.contains(t) {
                    out.push(t.clone());
                }
            }
            Token::Task(_, Some(t)) => {
                if !t.is_empty() && !out.contains(t) {
                    out.push(t.clone());
                }
            }
            _ => {}
        }
    }
}

fn contains_str(haystack: &str, needle: &str, match_case: bool) -> bool {
    if needle.is_empty() {
        return true;
    }
    if match_case {
        haystack.contains(needle)
    } else {
        haystack.to_lowercase().contains(&needle.to_lowercase())
    }
}

fn find_multi_ranges(line: &str, terms: &[String], match_case: bool) -> Vec<SearchRange> {
    let mut ranges = Vec::new();
    let lower_line = if match_case { None } else { Some(line.to_lowercase()) };
    let hay = lower_line.as_deref().unwrap_or(line);

    for term in terms {
        let needle = if match_case {
            std::borrow::Cow::Borrowed(term.as_str())
        } else {
            std::borrow::Cow::Owned(term.to_lowercase())
        };
        if needle.is_empty() {
            continue;
        }
        let u16_len = needle.encode_utf16().count();
        let mut start = 0;
        while let Some(pos) = hay[start..].find(needle.as_ref()) {
            let idx = start + pos;
            ranges.push(SearchRange {
                location: hay[..idx].encode_utf16().count(),
                length: u16_len,
            });
            start = idx + needle.len();
        }
    }

    ranges.sort_by_key(|r| (r.location, std::cmp::Reverse(r.length)));
    let mut merged: Vec<SearchRange> = Vec::new();
    for r in ranges {
        if let Some(last) = merged.last_mut() {
            if r.location < last.location + last.length {
                let end = (last.location + last.length).max(r.location + r.length);
                last.length = end - last.location;
                continue;
            }
        }
        merged.push(r);
    }
    merged
}

/// Replaces all query matches in `text`, returning `(updated_text, match_count)`.
pub fn replace_in_text(
    text: &str,
    query: &str,
    replacement: &str,
    match_case: bool,
    use_regex: bool,
) -> Result<(String, usize), String> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return Ok((text.to_string(), 0));
    }
    let pattern = if use_regex {
        if match_case {
            trimmed.to_string()
        } else {
            format!("(?i){trimmed}")
        }
    } else {
        let escaped = regex::escape(trimmed);
        if match_case {
            escaped
        } else {
            format!("(?i){escaped}")
        }
    };
    let re = regex::Regex::new(&pattern).map_err(|_| "That isn’t a valid regular expression.".to_string())?;
    let mut count = 0usize;
    let out = if use_regex {
        re.replace_all(text, |caps: &regex::Captures| {
            count += 1;
            let mut dst = String::new();
            caps.expand(replacement, &mut dst);
            dst
        })
        .into_owned()
    } else {
        re.replace_all(text, |_: &regex::Captures| {
            count += 1;
            replacement.to_string()
        })
        .into_owned()
    };
    Ok((out, count))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::note_parser;

    #[test]
    fn supports_tag_exclude_or_and_task_operators() {
        let t1 = "---\nstatus: active\n---\n# Kyber\n#lore/crystals\n- [ ] Find crystal\n".to_string();
        let t2 = "# Droids\n#tech\n- [x] Repair R2\n".to_string();
        let i1 = note_parser::parse(&t1);
        let i2 = note_parser::parse(&t2);
        let notes = vec![
            ("Lore/Kyber.md".to_string(), &t1, Some(&i1)),
            ("Tech/Droids.md".to_string(), &t2, Some(&i2)),
        ];

        assert_eq!(run_search(&notes, "tag:lore -droids", false, false, 20).hits.len(), 1);
        assert_eq!(run_search(&notes, "kyber OR repair", false, false, 20).hits.len(), 2);
        assert_eq!(run_search(&notes, "task-todo:crystal", false, false, 20).hits.len(), 1);
        assert_eq!(run_search(&notes, "[status:active]", false, false, 20).hits.len(), 1);
    }
}
