//! Frontmatter YAML property editing (`setProperty` from Bases / Inspector).

/// Sets or removes (`value == None`) a YAML frontmatter property in `text`.
pub fn set_property_in_text(text: &str, key: &str, value: Option<&PropertyEditValue>) -> String {
    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let lines: Vec<&str> = text.split('\n').map(|l| l.trim_end_matches('\r')).collect();

    let (has_fm, fm_end) = if lines.first().map(|l| l.trim()) == Some("---") {
        let end = lines.iter().enumerate().skip(1).find_map(|(i, l)| {
            let t = l.trim();
            if t == "---" || t == "..." { Some(i) } else { None }
        });
        match end {
            Some(i) => (true, i),
            None => (false, 0),
        }
    } else {
        (false, 0)
    };

    let formatted = value.map(|v| format_yaml_entry(key, v, eol));

    if !has_fm {
        return match formatted {
            Some(entry) => {
                if text.is_empty() {
                    format!("---{eol}{entry}{eol}---{eol}")
                } else {
                    format!("---{eol}{entry}{eol}---{eol}{text}")
                }
            }
            None => text.to_string(),
        };
    }

    let fm_lines = &lines[1..fm_end];
    let mut new_fm: Vec<String> = Vec::new();
    let mut replaced = false;
    let mut i = 0;

    while i < fm_lines.len() {
        let raw = fm_lines[i];
        let is_target_key = !raw.starts_with(' ')
            && !raw.starts_with('\t')
            && raw
                .split_once(':')
                .is_some_and(|(k, _)| k.trim().eq_ignore_ascii_case(key));

        if is_target_key {
            // Skip any indented list continuation lines belonging to this key.
            i += 1;
            while i < fm_lines.len() && (fm_lines[i].starts_with(' ') || fm_lines[i].starts_with('\t')) {
                i += 1;
            }
            if !replaced {
                if let Some(entry) = &formatted {
                    new_fm.push(entry.clone());
                }
                replaced = true;
            }
        } else {
            new_fm.push(raw.to_string());
            i += 1;
        }
    }

    if !replaced {
        if let Some(entry) = formatted {
            new_fm.push(entry);
        }
    }

    let body = lines[fm_end + 1..].join(eol);
    if new_fm.is_empty() {
        body
    } else {
        let fm_block = new_fm.join(eol);
        if body.is_empty() {
            format!("---{eol}{fm_block}{eol}---{eol}")
        } else {
            format!("---{eol}{fm_block}{eol}---{eol}{body}")
        }
    }
}

pub enum PropertyEditValue {
    Text(String),
    Bool(bool),
    List(Vec<String>),
}

fn format_yaml_entry(key: &str, val: &PropertyEditValue, eol: &str) -> String {
    match val {
        PropertyEditValue::Bool(b) => format!("{key}: {b}"),
        PropertyEditValue::Text(s) => format!("{key}: {}", yaml_scalar(s)),
        PropertyEditValue::List(items) => {
            if items.is_empty() {
                format!("{key}: []")
            } else {
                let mut out = format!("{key}:");
                for item in items {
                    out.push_str(eol);
                    out.push_str("  - ");
                    out.push_str(&yaml_scalar(item));
                }
                out
            }
        }
    }
}

fn yaml_scalar(s: &str) -> String {
    if s.is_empty()
        || s.contains(':')
        || s.contains('#')
        || s.starts_with('[')
        || s.starts_with('{')
        || s.starts_with('"')
        || s.starts_with('\'')
    {
        format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
    } else {
        s.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adds_updates_and_removes_frontmatter_properties() {
        let doc = "# Hello\n";
        let with_fm = set_property_in_text(doc, "status", Some(&PropertyEditValue::Text("draft".into())));
        assert!(with_fm.starts_with("---\nstatus: draft\n---\n# Hello"));

        let updated = set_property_in_text(&with_fm, "status", Some(&PropertyEditValue::Text("done".into())));
        assert!(updated.contains("status: done"));
        assert!(!updated.contains("draft"));

        let removed = set_property_in_text(&updated, "status", None);
        assert_eq!(removed, "# Hello\n");
    }
}
