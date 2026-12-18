//! Unlinked mentions detection and conversion to wikilinks (LNK-15).

use serde::{Deserialize, Serialize};
use crate::paths;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Mention {
    pub source: String,
    pub title: String,
    pub context: String,
    pub line: usize,
}

/// Finds unlinked occurrences of `terms` (the target note's title and aliases) in `source_text`.
pub fn find_mentions_in_note(
    source_path: &str,
    source_text: &str,
    terms: &[String],
) -> Vec<Mention> {
    let active_terms: Vec<&str> = terms
        .iter()
        .map(|s| s.trim())
        .filter(|s| s.len() >= 2)
        .collect();
    if active_terms.is_empty() {
        return Vec::new();
    }

    let pattern = active_terms
        .iter()
        .map(|t| regex::escape(t))
        .collect::<Vec<_>>()
        .join("|");
    let Ok(re) = regex::Regex::new(&format!(r"(?i)\b(?:{pattern})\b")) else {
        return Vec::new();
    };

    let mut out = Vec::new();
    let mut in_fence: Option<char> = None;
    let mut in_fm = false;

    for (idx, line) in source_text.lines().enumerate() {
        let trimmed = line.trim();
        if idx == 0 && trimmed == "---" {
            in_fm = true;
            continue;
        }
        if in_fm {
            if trimmed == "---" || trimmed == "..." {
                in_fm = false;
            }
            continue;
        }
        if let Some(ch) = in_fence {
            if trimmed.starts_with(ch) && trimmed.chars().take_while(|&c| c == ch).count() >= 3 {
                in_fence = None;
            }
            continue;
        }
        if trimmed.starts_with("```") {
            in_fence = Some('`');
            continue;
        }
        if trimmed.starts_with("~~~") {
            in_fence = Some('~');
            continue;
        }

        // Skip lines where every match is already inside [[...]] or inline code.
        let mut found = false;
        for m in re.find_iter(line) {
            if !is_inside_link_or_code(line, m.start(), m.end()) {
                found = true;
                break;
            }
        }
        if found {
            out.push(Mention {
                source: source_path.to_string(),
                title: paths::stem(source_path).to_string(),
                context: trimmed.to_string(),
                line: idx + 1,
            });
        }
    }
    out
}

/// Converts unlinked mentions of `target_title` (and `aliases`) in `source_text` into `[[target_title]]`.
pub fn link_mentions_in_text(source_text: &str, target_title: &str, aliases: &[String]) -> Option<String> {
    let mut terms = vec![target_title.to_string()];
    terms.extend(aliases.iter().cloned());
    let active_terms: Vec<&str> = terms.iter().map(|s| s.trim()).filter(|s| s.len() >= 2).collect();
    if active_terms.is_empty() {
        return None;
    }
    let pattern = active_terms
        .iter()
        .map(|t| regex::escape(t))
        .collect::<Vec<_>>()
        .join("|");
    let re = regex::Regex::new(&format!(r"(?i)\b(?:{pattern})\b")).ok()?;

    let mut changed = false;
    let mut out_lines = Vec::new();
    let mut in_fence: Option<char> = None;
    let mut in_fm = false;

    for (idx, line) in source_text.split('\n').enumerate() {
        let trimmed = line.trim();
        if idx == 0 && trimmed == "---" {
            in_fm = true;
            out_lines.push(line.to_string());
            continue;
        }
        if in_fm {
            if trimmed == "---" || trimmed == "..." {
                in_fm = false;
            }
            out_lines.push(line.to_string());
            continue;
        }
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

        let mut new_line = String::with_capacity(line.len());
        let mut last = 0;
        for m in re.find_iter(line) {
            if is_inside_link_or_code(line, m.start(), m.end()) {
                continue;
            }
            changed = true;
            new_line.push_str(&line[last..m.start()]);
            let matched = m.as_str();
            if matched.eq_ignore_ascii_case(target_title) {
                new_line.push_str(&format!("[[{matched}]]"));
            } else {
                new_line.push_str(&format!("[[{target_title}|{matched}]]"));
            }
            last = m.end();
        }
        new_line.push_str(&line[last..]);
        out_lines.push(new_line);
    }

    if changed { Some(out_lines.join("\n")) } else { None }
}

fn is_inside_link_or_code(line: &str, start: usize, _end: usize) -> bool {
    let before = &line[..start];
    if before.matches('`').count() % 2 == 1 {
        return true;
    }
    if let Some(open) = before.rfind("[[") {
        if !before[open..].contains("]]") {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_unlinked_mentions_and_ignores_linked_ones() {
        let text = "We visited [[Ilum]] yesterday.\nIlum is cold.\n`Ilum` in code.\n";
        let hits = find_mentions_in_note("Log.md", text, &["Ilum".to_string()]);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].line, 2);
    }
}
