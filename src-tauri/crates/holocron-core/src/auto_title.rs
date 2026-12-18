//! Auto-titling newly created "Untitled" notes from their first heading/line (`src/core/autoTitle.ts`).

use crate::paths;

pub fn is_placeholder_name(rel_path: &str) -> bool {
    let s = paths::stem(rel_path);
    if s.eq_ignore_ascii_case("untitled") {
        return true;
    }
    if let Some(rest) = s.strip_prefix("Untitled ").or_else(|| s.strip_prefix("untitled ")) {
        return !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit());
    }
    false
}

/// Derives a safe Windows filename stem from the first non-empty body line (skipping YAML frontmatter).
pub fn title_from_content(text: &str) -> Option<String> {
    let lines: Vec<&str> = text.lines().collect();
    let mut start = 0usize;
    if lines.first().map(|l| l.trim()) == Some("---") {
        if let Some(end) = lines.iter().enumerate().skip(1).find_map(|(i, l)| {
            let t = l.trim();
            if t == "---" || t == "..." { Some(i) } else { None }
        }) {
            start = end + 1;
        }
    }

    let first_line = lines[start..].iter().map(|l| l.trim()).find(|l| !l.is_empty())?;
    // Strip leading markdown heading markers, bullets, quotes, and inline formatting.
    let stripped = first_line
        .trim_start_matches('#')
        .trim_start_matches(['>', '-', '*', '+', ' '])
        .replace("**", "")
        .replace("__", "")
        .replace('`', "");

    let clean: String = stripped
        .chars()
        .filter(|c| !matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') && !c.is_control())
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .trim_matches(['.', ' '])
        .to_string();

    if clean.is_empty() {
        return None;
    }
    let truncated: String = clean.chars().take(80).collect();
    let final_title = truncated.trim_end_matches(['.', ' ']).to_string();
    if final_title.is_empty() { None } else { Some(final_title) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn derives_clean_title_skipping_frontmatter() {
        assert!(is_placeholder_name("Folder/Untitled 2.md"));
        assert!(!is_placeholder_name("Folder/Notes.md"));
        let md = "---\ntags: [test]\n---\n\n# **Kyber**: Crystal Notes?\nBody here";
        assert_eq!(title_from_content(md).as_deref(), Some("Kyber Crystal Notes"));
    }
}
