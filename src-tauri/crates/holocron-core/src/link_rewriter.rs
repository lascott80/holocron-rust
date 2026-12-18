//! Link rewriting when a note or folder is renamed or moved.

use crate::paths;

/// Rewrites `[[old]]`, `[[old|alias]]`, `[[old#heading]]` references inside `text`
/// when `old_path` moves/renames to `new_path`. Returns `Some(updated)` only if changed.
pub fn rewrite_links_in_text(text: &str, old_path: &str, new_path: &str) -> Option<String> {
    let old_stem = paths::stem(old_path);
    let new_stem = paths::stem(new_path);
    let old_no_ext = paths::without_extension(old_path);
    let new_no_ext = paths::without_extension(new_path);

    let mut out = String::with_capacity(text.len());
    let mut changed = false;
    let bytes = text.as_bytes();
    let mut i = 0;

    while i < bytes.len() {
        if i + 1 < bytes.len() && bytes[i] == b'[' && bytes[i + 1] == b'[' {
            let start = i + 2;
            if let Some(rel_end) = text[start..].find("]]") {
                let inner = &text[start..start + rel_end];
                let (target_and_heading, alias_part) = match inner.find('|') {
                    Some(p) => (&inner[..p], Some(&inner[p..])),
                    None => (inner, None),
                };
                let (target, heading_part) = match target_and_heading.find('#') {
                    Some(p) => (&target_and_heading[..p], Some(&target_and_heading[p..])),
                    None => (target_and_heading, None),
                };
                let t_trim = target.trim();
                let replacement_target = if t_trim.eq_ignore_ascii_case(old_no_ext) || t_trim.eq_ignore_ascii_case(old_path) {
                    Some(new_no_ext)
                } else if !t_trim.contains('/') && t_trim.eq_ignore_ascii_case(old_stem) {
                    Some(new_stem)
                } else {
                    None
                };

                if let Some(new_t) = replacement_target {
                    if new_t != t_trim {
                        changed = true;
                        out.push_str("[[");
                        out.push_str(new_t);
                        if let Some(h) = heading_part {
                            out.push_str(h);
                        }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rewrites_wikilinks_preserving_headings_and_aliases() {
        let src = "See [[Ilum]], [[Ilum#Caves|the caves]], and [[Lore/Ilum]].";
        let updated = rewrite_links_in_text(src, "Lore/Ilum.md", "Lore/Starkiller.md").unwrap();
        assert_eq!(
            updated,
            "See [[Starkiller]], [[Starkiller#Caves|the caves]], and [[Lore/Starkiller]]."
        );
    }
}
