//! Fast single-pass markdown note parser for headings, links, tags, aliases,
//! frontmatter properties, and checklist tasks.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Heading {
    pub level: u8,
    pub text: String,
    /// 1-based line number.
    pub line: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Property {
    pub key: String,
    pub values: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Task {
    pub line: usize,
    pub status: String,
    pub done: bool,
    pub text: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NoteInfo {
    pub headings: Vec<Heading>,
    pub links: Vec<String>,
    pub link_lines: Vec<(String, usize, String)>,
    pub tags: Vec<String>,
    pub aliases: Vec<String>,
    pub properties: Vec<Property>,
    pub tasks: Vec<Task>,
}

pub fn parse(text: &str) -> NoteInfo {
    let mut info = NoteInfo::default();
    let lines: Vec<&str> = text.lines().collect();
    let mut idx = 0;

    // 1. Optional YAML frontmatter at top of file.
    if lines.first().map(|l| l.trim()) == Some("---") {
        let mut end = None;
        for (i, line) in lines.iter().enumerate().skip(1) {
            let trimmed = line.trim();
            if trimmed == "---" || trimmed == "..." {
                end = Some(i);
                break;
            }
        }
        if let Some(fm_end) = end {
            parse_frontmatter(&lines[1..fm_end], &mut info);
            idx = fm_end + 1;
        }
    }

    // 2. Body pass (skip fenced code blocks).
    let mut in_fence: Option<char> = None;
    let mut seen_tags: Vec<String> = info.tags.clone();

    while idx < lines.len() {
        let line = lines[idx];
        let line_no = idx + 1;
        let trimmed = line.trim_start();

        if let Some(fence_ch) = in_fence {
            if trimmed.starts_with(fence_ch) && trimmed.chars().take_while(|&c| c == fence_ch).count() >= 3 {
                in_fence = None;
            }
            idx += 1;
            continue;
        }
        if trimmed.starts_with("```") {
            in_fence = Some('`');
            idx += 1;
            continue;
        }
        if trimmed.starts_with("~~~") {
            in_fence = Some('~');
            idx += 1;
            continue;
        }

        // ATX Heading: `# Heading`
        if trimmed.starts_with('#') {
            let hashes = trimmed.chars().take_while(|&c| c == '#').count();
            if (1..=6).contains(&hashes) {
                let rest = &trimmed[hashes..];
                if rest.is_empty() || rest.starts_with(' ') || rest.starts_with('\t') {
                    let heading_text = rest.trim().trim_end_matches('#').trim().to_string();
                    if !heading_text.is_empty() {
                        info.headings.push(Heading {
                            level: hashes as u8,
                            text: heading_text,
                            line: line_no,
                        });
                    }
                }
            }
        }

        // Checklist task: `- [ ] ...` / `* [x] ...`
        if let Some(task) = parse_task_line(trimmed, line_no) {
            info.tasks.push(task);
        }

        // Wikilinks: `[[Target|Alias]]` / `[[Target#Heading]]` (skipping embeds `![[...]]`)
        extract_wikilinks(line, line_no, &mut info);

        // Inline tags: `#tag/subtag`
        extract_inline_tags(line, &mut seen_tags);

        idx += 1;
    }

    // Deduplicate tags case-insensitively while preserving first casing.
    let mut dedup_tags = Vec::new();
    let mut lower_seen = std::collections::HashSet::new();
    for tag in seen_tags {
        let lower = tag.to_ascii_lowercase();
        if lower_seen.insert(lower) {
            dedup_tags.push(tag);
        }
    }
    info.tags = dedup_tags;

    info
}

fn parse_frontmatter(lines: &[&str], info: &mut NoteInfo) {
    let mut current_key: Option<String> = None;
    let mut current_vals: Vec<String> = Vec::new();

    let flush = |key: &mut Option<String>, vals: &mut Vec<String>, info: &mut NoteInfo| {
        if let Some(k) = key.take() {
            let k_lower = k.to_ascii_lowercase();
            if k_lower == "tags" || k_lower == "tag" {
                for v in vals.iter() {
                    let cleaned = v.trim().trim_start_matches('#').to_string();
                    if !cleaned.is_empty() {
                        info.tags.push(cleaned);
                    }
                }
            } else if k_lower == "aliases" || k_lower == "alias" {
                for v in vals.iter() {
                    let cleaned = v.trim().to_string();
                    if !cleaned.is_empty() {
                        info.aliases.push(cleaned);
                    }
                }
            }
            info.properties.push(Property {
                key: k,
                values: std::mem::take(vals),
            });
        }
    };

    for &raw in lines {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if (raw.starts_with(' ') || raw.starts_with('\t')) && trimmed.starts_with("- ") {
            if current_key.is_some() {
                current_vals.push(unquote(trimmed[2..].trim()));
            }
            continue;
        }
        if let Some(colon) = raw.find(':') {
            let key = raw[..colon].trim();
            if !key.is_empty() && !key.starts_with('-') {
                flush(&mut current_key, &mut current_vals, info);
                let val_part = raw[colon + 1..].trim();
                current_key = Some(key.to_string());
                if val_part.starts_with('[') && val_part.ends_with(']') && val_part.len() >= 2 {
                    for item in val_part[1..val_part.len() - 1].split(',') {
                        let clean = unquote(item.trim());
                        if !clean.is_empty() {
                            current_vals.push(clean);
                        }
                    }
                } else if !val_part.is_empty() {
                    current_vals.push(unquote(val_part));
                }
            }
        }
    }
    flush(&mut current_key, &mut current_vals, info);
}

fn unquote(s: &str) -> String {
    if s.len() >= 2 && ((s.starts_with('"') && s.ends_with('"')) || (s.starts_with('\'') && s.ends_with('\''))) {
        s[1..s.len() - 1].to_string()
    } else {
        s.to_string()
    }
}

fn parse_task_line(trimmed: &str, line_no: usize) -> Option<Task> {
    let rest = trimmed
        .strip_prefix("- ")
        .or_else(|| trimmed.strip_prefix("* "))
        .or_else(|| trimmed.strip_prefix("+ "))?;
    let bytes = rest.as_bytes();
    if bytes.len() >= 4 && bytes[0] == b'[' && bytes[2] == b']' && bytes[3] == b' ' {
        let ch = bytes[1] as char;
        let done = ch == 'x' || ch == 'X';
        Some(Task {
            line: line_no,
            status: ch.to_string(),
            done,
            text: rest[4..].trim().to_string(),
        })
    } else {
        None
    }
}

fn extract_wikilinks(line: &str, line_no: usize, info: &mut NoteInfo) {
    let bytes = line.as_bytes();
    let mut i = 0;
    while i + 1 < bytes.len() {
        if bytes[i] == b'[' && bytes[i + 1] == b'[' {
            let is_embed = i > 0 && bytes[i - 1] == b'!';
            let start = i + 2;
            if let Some(rel_end) = line[start..].find("]]") {
                let inner = &line[start..start + rel_end];
                if !is_embed {
                    let without_alias = inner.split('|').next().unwrap_or("").trim();
                    let target = without_alias.split('#').next().unwrap_or("").trim();
                    if !target.is_empty() {
                        let t = target.to_string();
                        info.links.push(t.clone());
                        info.link_lines.push((t, line_no, line.trim().to_string()));
                    }
                }
                i = start + rel_end + 2;
                continue;
            }
        }
        i += 1;
    }
}

fn extract_inline_tags(line: &str, out: &mut Vec<String>) {
    let bytes = line.as_bytes();
    let mut i = 0;
    let mut in_code = false;
    while i < bytes.len() {
        if bytes[i] == b'`' {
            in_code = !in_code;
            i += 1;
            continue;
        }
        if !in_code && bytes[i] == b'#' {
            let prev_ok = i == 0 || bytes[i - 1].is_ascii_whitespace() || bytes[i - 1] == b'(';
            if prev_ok && i + 1 < bytes.len() {
                let next = bytes[i + 1];
                if next.is_ascii_alphabetic() || next == b'_' {
                    let start = i + 1;
                    let mut end = start;
                    while end < bytes.len() {
                        let b = bytes[end];
                        if b.is_ascii_alphanumeric() || b == b'_' || b == b'-' || b == b'/' {
                            end += 1;
                        } else {
                            break;
                        }
                    }
                    let tag = line[start..end].trim_end_matches('/');
                    if !tag.is_empty() {
                        out.push(tag.to_string());
                    }
                    i = end;
                    continue;
                }
            }
        }
        i += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_frontmatter_headings_links_tags_and_tasks() {
        let md = "\
---
tags: [jedi, lore/kyber]
aliases:
  - Crystal Guide
status: active
---
# Kyber Crystals

Found on [[Ilum]] and [[Jedha#Temples|Jedha]].
Also #force/light and `- [ ]` in code.

- [ ] Visit Ilum
- [x] Build lightsaber
";
        let parsed = parse(md);
        assert_eq!(parsed.headings.len(), 1);
        assert_eq!(parsed.headings[0].text, "Kyber Crystals");
        assert_eq!(parsed.links, vec!["Ilum", "Jedha"]);
        assert_eq!(parsed.aliases, vec!["Crystal Guide"]);
        assert_eq!(parsed.tags, vec!["jedi", "lore/kyber", "force/light"]);
        assert_eq!(parsed.tasks.len(), 2);
        assert!(!parsed.tasks[0].done);
        assert!(parsed.tasks[1].done);
    }
}
