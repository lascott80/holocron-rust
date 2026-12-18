//! Attachment naming, MIME extension lookup, resolution, and embed syntax.

use chrono::Local;
use crate::paths;

pub fn extension_for_mime(mime: &str) -> &'static str {
    let base = mime.split(';').next().unwrap_or("").trim().to_ascii_lowercase();
    match base.as_str() {
        "image/png" => "png",
        "image/jpeg" | "image/jpg" | "image/pjpeg" => "jpg",
        "image/gif" => "gif",
        "image/webp" => "webp",
        "image/svg+xml" => "svg",
        "image/bmp" | "image/x-ms-bmp" => "bmp",
        "image/tiff" => "tiff",
        "image/heic" => "heic",
        "image/heif" => "heif",
        "image/avif" => "avif",
        "image/x-icon" | "image/vnd.microsoft.icon" => "ico",
        "application/pdf" => "pdf",
        _ => "png",
    }
}

pub fn is_embeddable(path: &str) -> bool {
    if paths::is_image(path) {
        return true;
    }
    let ext = path.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    matches!(
        ext.as_str(),
        "mp4" | "webm" | "mov" | "m4v" | "ogv" | "mp3" | "wav" | "m4a" | "ogg" | "flac" | "aac" | "opus" | "pdf"
    )
}

pub fn is_generic_pasted_name(name: &str) -> bool {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return true;
    }
    let stem = paths::stem(trimmed).to_ascii_lowercase();
    matches!(stem.as_str(), "image" | "paste" | "pasted" | "clipboard" | "blob")
}

pub fn pasted_image_name(mime: &str) -> String {
    let ext = extension_for_mime(mime);
    let ts = Local::now().format("%Y%m%d%H%M%S");
    format!("Pasted image {ts}.{ext}")
}

/// Strips Windows-forbidden characters from a file name, returning `(base, ext)`.
pub fn sanitize_attachment_name(raw: &str, fallback: &str) -> (String, String) {
    let file_only = raw.rsplit(['/', '\\']).next().unwrap_or(raw).trim();
    let (raw_base, raw_ext) = match file_only.rfind('.') {
        Some(dot) if dot > 0 && dot + 1 < file_only.len() => (&file_only[..dot], &file_only[dot + 1..]),
        _ => (file_only, ""),
    };
    let clean_base: String = raw_base
        .chars()
        .filter(|c| !matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') && !c.is_control())
        .collect::<String>()
        .trim_matches(|c: char| c == '.' || c.is_whitespace())
        .to_string();
    let clean_ext: String = raw_ext
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect::<String>()
        .to_ascii_lowercase();
    let base = if clean_base.is_empty() {
        fallback.to_string()
    } else {
        clean_base
    };
    (base, clean_ext)
}

/// Returns the markdown embed or wikilink for an attachment vault path.
pub fn attachment_link_syntax(vault_path: &str, is_unique_name: bool) -> String {
    let target = if is_unique_name {
        paths::basename(vault_path)
    } else {
        vault_path
    };
    if is_embeddable(vault_path) {
        format!("![[{target}]]")
    } else {
        format!("[[{target}]]")
    }
}

/// Resolves an attachment target against the vault's attachment list.
pub fn resolve_attachment(target: &str, from_note: &str, attachments: &[String]) -> Option<String> {
    let clean = target.trim().replace('\\', "/");
    if clean.is_empty() {
        return None;
    }
    let clean_lower = clean.trim_start_matches('/').to_ascii_lowercase();

    // 1. Relative to note's folder
    if !clean.starts_with('/') {
        let dir = paths::dirname(from_note);
        let rel = if dir.is_empty() {
            clean_lower.clone()
        } else {
            format!("{}/{clean_lower}", dir.to_ascii_lowercase())
        };
        if let Some(found) = attachments.iter().find(|a| a.to_ascii_lowercase() == rel) {
            return Some(found.clone());
        }
    }

    // 2. Exact vault-relative path
    if let Some(found) = attachments.iter().find(|a| a.to_ascii_lowercase() == clean_lower) {
        return Some(found.clone());
    }

    // 3. Bare filename match (nearest to root)
    if !clean.contains('/') {
        return attachments
            .iter()
            .filter(|a| paths::basename(a).eq_ignore_ascii_case(&clean))
            .min_by_key(|a| a.matches('/').count())
            .cloned();
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitizes_and_formats_attachments() {
        assert_eq!(sanitize_attachment_name("my:photo?.PNG", "Attachment"), ("myphoto".into(), "png".into()));
        assert_eq!(attachment_link_syntax("Attachments/pic.png", true), "![[pic.png]]");
        assert_eq!(attachment_link_syntax("Attachments/doc.docx", true), "[[doc.docx]]");
    }
}
