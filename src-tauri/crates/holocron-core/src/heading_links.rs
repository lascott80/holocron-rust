//! Rewrites `[[Note#Old Heading]]` fragment links when a heading is renamed (`LNK-16`).

use crate::paths;

/// Rewrites `[[note_stem#old_heading]]` (and `[[note_path#old_heading|alias]]`) inside `text`.
pub fn rewrite_heading_links(
    text: &str,
    note_path: &str,
    old_heading: &str,
    new_heading: &str,
) -> Option<String> {
    if old_heading.trim().is_empty()
        || new_heading.trim().is_empty()
        || old_heading.eq_ignore_ascii_case(new_heading)
    {
        return None;
    }
    let stem = paths::stem(note_path);
    let no_ext = paths::without_extension(note_path);
    let mut out = String::with_capacity(text.len());
    let mut changed = false;
    let bytes = text.as_bytes();
    let mut i = 0;

    while i < bytes.len() {
        if i + 1 < bytes.len() && bytes[i] == b'[' && bytes[i + 1] == b'[' {
            let start = i + 2;
            if let Some(rel_end) = text[start..].find("]]") {
                let inner = &text[start..start + rel_end];
                let (target_and_frag, alias_part) = match inner.find('|') {
                    Some(p) => (&inner[..p], Some(&inner[p..])),
                    None => (inner, None),
                };
                if let Some(hash) = target_and_frag.find('#') {
                    let target = target_and_frag[..hash].trim();
                    let frag = target_and_frag[hash + 1..].trim();
                    let target_matches = target.is_empty()
                        || target.eq_ignore_ascii_case(stem)
                        || target.eq_ignore_ascii_case(no_ext)
                        || target.eq_ignore_ascii_case(note_path);
                    if target_matches && frag.eq_ignore_ascii_case(old_heading.trim()) {
                        changed = true;
                        out.push_str("[[");
                        out.push_str(target);
                        out.push('#');
                        out.push_str(new_heading.trim());
                        if let Some(a) = alias_part {
                            out.push_str(a);
                        }
                        out.push_str("]]");
                        i = start + rel_end + 2;
                        continue;
                    }
                }
            }
        }
        let ch = text[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }

    if changed { Some(out) } else { None }
}

/// Splits a markdown note at the 1-based `line` of a heading, returning `(heading_title, remaining_note, extracted_section)`.
pub fn split_at_heading(text: &str, heading_line: usize) -> Option<(String, String, String)> {
    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let lines: Vec<&str> = text.split('\n').map(|l| l.trim_end_matches('\r')).collect();
    let idx = heading_line.checked_sub(1)?;
    let start_line = *lines.get(idx)?;
    let trimmed = start_line.trim_start();
    let level = trimmed.chars().take_while(|&c| c == '#').count();
    if !(1..=6).contains(&level) {
        return None;
    }
    let title = trimmed[level..].trim().trim_end_matches('#').trim().to_string();
    if title.is_empty() {
        return None;
    }

    // Section continues until the next heading of equal or higher (smaller number) level.
    let mut end = lines.len();
    for (j, line) in lines.iter().enumerate().skip(idx + 1) {
        let t = line.trim_start();
        if t.starts_with('#') {
            let l = t.chars().take_while(|&c| c == '#').count();
            if (1..=level).contains(&l) && t[l..].starts_with([' ', '\t']) {
                end = j;
                break;
            }
        }
    }

    let extracted = lines[idx..end].join(eol);
    let mut remaining = Vec::with_capacity(lines.len() - (end - idx) + 1);
    remaining.extend_from_slice(&lines[..idx]);
    remaining.push("");
    let link_placeholder = format!("[[{title}]]");
    let mut before = lines[..idx].join(eol);
    if !before.is_empty() && !before.ends_with(eol) {
        before.push_str(eol);
    }
    let after = lines[end..].join(eol);
    let rest = if after.is_empty() {
        format!("{before}{link_placeholder}{eol}")
    } else {
        format!("{before}{link_placeholder}{eol}{eol}{after}")
    };
    Some((title, rest, extracted))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rewrites_heading_links_and_splits_section() {
        let src = "See [[Plan#Old Step|step]] and [[#Old Step]].";
        let out = rewrite_heading_links(src, "Work/Plan.md", "Old Step", "New Step").unwrap();
        assert_eq!(out, "See [[Plan#New Step|step]] and [[#New Step]].");

        let note = "# Top\nIntro\n## Part A\nBody A\n## Part B\nBody B";
        let (title, rest, extracted) = split_at_heading(note, 3).unwrap();
        assert_eq!(title, "Part A");
        assert_eq!(extracted, "## Part A\nBody A");
        assert!(rest.contains("[[Part A]]"));
        assert!(rest.contains("## Part B"));
    }
}
