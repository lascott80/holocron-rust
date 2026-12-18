//! Vault-relative path helpers ("/"-separated), mirroring `src/core/paths.ts`.

use std::cmp::Ordering;

pub fn is_note(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    lower.ends_with(".md") || lower.ends_with(".markdown")
}

pub fn is_canvas(path: &str) -> bool {
    path.to_ascii_lowercase().ends_with(".canvas")
}

pub fn is_base(path: &str) -> bool {
    path.to_ascii_lowercase().ends_with(".base")
}

pub fn is_viewer_file(path: &str) -> bool {
    is_canvas(path) || is_base(path)
}

pub fn is_hidden(path: &str) -> bool {
    path.split('/').any(|seg| seg.starts_with('.'))
}

pub fn basename(path: &str) -> &str {
    match path.rfind('/') {
        Some(idx) => &path[idx + 1..],
        None => path,
    }
}

pub fn dirname(path: &str) -> &str {
    match path.rfind('/') {
        Some(idx) => &path[..idx],
        None => "",
    }
}

pub fn stem(path: &str) -> &str {
    let base = basename(path);
    match base.rfind('.') {
        Some(dot) if dot > 0 => &base[..dot],
        _ => base,
    }
}

pub fn without_extension(path: &str) -> &str {
    let slash = path.rfind('/').map(|i| i + 1).unwrap_or(0);
    match path[slash..].rfind('.') {
        Some(dot) if dot > 0 => &path[..slash + dot],
        _ => path,
    }
}

pub fn is_image(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    matches!(
        lower.rsplit('.').next(),
        Some(
            "png"
                | "jpg"
                | "jpeg"
                | "gif"
                | "webp"
                | "svg"
                | "bmp"
                | "tif"
                | "tiff"
                | "heic"
                | "avif"
                | "ico"
        )
    )
}

/// Natural case-insensitive comparison ("Note 2" before "Note 10").
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let mut ia = a.chars().peekable();
    let mut ib = b.chars().peekable();

    loop {
        match (ia.peek().copied(), ib.peek().copied()) {
            (None, None) => return a.cmp(b),
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(ca), Some(cb)) if ca.is_ascii_digit() && cb.is_ascii_digit() => {
                let mut na = String::new();
                while let Some(&c) = ia.peek() {
                    if c.is_ascii_digit() {
                        na.push(c);
                        ia.next();
                    } else {
                        break;
                    }
                }
                let mut nb = String::new();
                while let Some(&c) = ib.peek() {
                    if c.is_ascii_digit() {
                        nb.push(c);
                        ib.next();
                    } else {
                        break;
                    }
                }
                let ta = na.trim_start_matches('0');
                let tb = nb.trim_start_matches('0');
                let ord = ta.len().cmp(&tb.len()).then_with(|| ta.cmp(tb));
                if ord != Ordering::Equal {
                    return ord;
                }
            }
            (Some(ca), Some(cb)) => {
                ia.next();
                ib.next();
                let ord = ca.to_lowercase().cmp(cb.to_lowercase());
                if ord != Ordering::Equal {
                    return ord;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn natural_sorting_orders_numbers() {
        let mut names = vec!["Note 10.md", "Note 2.md", "note 1.md", "Note 20.md"];
        names.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(names, vec!["note 1.md", "Note 2.md", "Note 10.md", "Note 20.md"]);
    }

    #[test]
    fn path_helpers_match_spec() {
        assert_eq!(stem("Lore/Kyber Crystal.md"), "Kyber Crystal");
        assert_eq!(dirname("Lore/Kyber Crystal.md"), "Lore");
        assert_eq!(dirname("Top.md"), "");
        assert!(is_note("hello.MD"));
        assert!(is_canvas("board.canvas"));
        assert!(is_base("books.base"));
    }
}
