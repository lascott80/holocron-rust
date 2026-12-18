//! Vault-confined `holocron-asset` URI scheme protocol handler with HTTP Range support.
//! Serves images, audio, video, and PDFs inside the active vault to WebView2.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Component, Path, PathBuf};

use tauri::http::{header, Request, Response, StatusCode};

/// Parses `holocron-asset://<kind>/<target>?from=<note>` or `http://holocron-asset.localhost/<kind>/<target>?from=<note>`.
pub fn parse_asset_url(raw: &str) -> Option<(String, String, String)> {
    let rest = raw
        .strip_prefix("holocron-asset://")
        .or_else(|| raw.strip_prefix("http://holocron-asset.localhost/"))
        .or_else(|| raw.strip_prefix("https://holocron-asset.localhost/"))?;
    let (path_part, query_part) = match rest.split_once('?') {
        Some((p, q)) => (p, Some(q)),
        None => (rest, None),
    };
    let (kind, encoded_target) = path_part.split_once('/')?;
    if kind != "embed" && kind != "relative" {
        return None;
    }
    let target = urlencoding::decode(encoded_target.trim_start_matches('/')).ok()?.into_owned();
    if target.is_empty() {
        return None;
    }
    let from = query_part
        .and_then(|q| {
            q.split('&').find_map(|pair| {
                let (k, v) = pair.split_once('=')?;
                if k == "from" {
                    urlencoding::decode(v).ok().map(|s| s.into_owned())
                } else {
                    None
                }
            })
        })
        .unwrap_or_default();
    Some((kind.to_string(), target, from))
}

pub fn resolve_asset_path(root: &Path, kind: &str, target: &str, from: &str, attachments: &[String]) -> Option<PathBuf> {
    let trimmed = target.replace('\\', "/");
    let clean = trimmed.trim_start_matches('/');
    if clean.is_empty() {
        return None;
    }
    if let Some(rel) = holocron_core::attachments::resolve_attachment(clean, from, attachments) {
        let p = root.join(rel.replace('/', std::path::MAIN_SEPARATOR_STR));
        if p.is_file() {
            if let Some(confined) = confine_to_vault(root, &p) {
                return Some(confined);
            }
        }
    }
    resolve_confined(root, kind, clean, from)
}

pub fn handle_asset_request(
    vault_info: Option<(PathBuf, Vec<String>)>,
    request: Request<Vec<u8>>,
) -> Response<Vec<u8>> {
    let not_found = || {
        Response::builder()
            .status(StatusCode::NOT_FOUND)
            .header(header::CONTENT_TYPE, "text/plain")
            .body(b"Not found".to_vec())
            .unwrap()
    };

    let Some((root, attachments)) = vault_info else {
        return not_found();
    };

    let uri = request.uri();
    let path_str = uri.path().trim_start_matches('/');
    let mut parts = path_str.splitn(2, '/');
    let kind = parts.next().unwrap_or("");
    let encoded_target = parts.next().unwrap_or("");
    let Ok(target) = urlencoding::decode(encoded_target) else {
        return not_found();
    };
    let from = uri
        .query()
        .and_then(|q| {
            q.split('&').find_map(|pair| {
                let (k, v) = pair.split_once('=')?;
                if k == "from" {
                    urlencoding::decode(v).ok().map(|s| s.into_owned())
                } else {
                    None
                }
            })
        })
        .unwrap_or_default();

    let Some(file_path) = resolve_asset_path(&root, kind, &target, &from, &attachments) else {
        return not_found();
    };

    let Ok(mut file) = File::open(&file_path) else {
        return not_found();
    };
    let Ok(meta) = file.metadata() else {
        return not_found();
    };
    let total_len = meta.len();
    let mime = mime_guess::from_path(&file_path).first_or_octet_stream().to_string();

    if let Some(range_val) = request.headers().get(header::RANGE).and_then(|h| h.to_str().ok()) {
        if let Some((start, end)) = parse_range(range_val, total_len) {
            let chunk_len = (end - start + 1) as usize;
            let mut buf = vec![0u8; chunk_len];
            if file.seek(SeekFrom::Start(start)).is_ok() && file.read_exact(&mut buf).is_ok() {
                return Response::builder()
                    .status(StatusCode::PARTIAL_CONTENT)
                    .header(header::CONTENT_TYPE, mime)
                    .header(header::ACCEPT_RANGES, "bytes")
                    .header(header::CONTENT_LENGTH, chunk_len.to_string())
                    .header(header::CONTENT_RANGE, format!("bytes {start}-{end}/{total_len}"))
                    .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
                    .body(buf)
                    .unwrap();
            }
        }
    }

    let mut data = Vec::with_capacity(total_len as usize);
    if file.read_to_end(&mut data).is_err() {
        return not_found();
    }

    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, mime)
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CONTENT_LENGTH, data.len().to_string())
        .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
        .body(data)
        .unwrap()
}

fn resolve_confined(root: &Path, kind: &str, target: &str, from: &str) -> Option<PathBuf> {
    let clean_target = target.replace('\\', "/").trim_start_matches('/').to_string();
    if clean_target.is_empty() {
        return None;
    }

    let base_dir = holocron_core::paths::dirname(from);
    let candidate = if kind == "relative" {
        let joined = if base_dir.is_empty() {
            root.join(&clean_target)
        } else {
            root.join(base_dir).join(&clean_target)
        };
        if joined.is_file() {
            Some(joined)
        } else {
            let direct = root.join(&clean_target);
            if direct.is_file() { Some(direct) } else { None }
        }
    } else {
        let direct = root.join(&clean_target);
        if direct.is_file() {
            Some(direct)
        } else {
            // Check note's folder, Attachments/<noteStem>/, and Attachments/.
            let mut found = None;
            if !base_dir.is_empty() {
                let beside = root.join(base_dir).join(&clean_target);
                if beside.is_file() {
                    found = Some(beside);
                }
            }
            if found.is_none() && !from.is_empty() {
                let (stem_clean, _) = holocron_core::attachments::sanitize_attachment_name(
                    holocron_core::paths::stem(from),
                    "Note",
                );
                let per_note = root.join("Attachments").join(&stem_clean).join(&clean_target);
                if per_note.is_file() {
                    found = Some(per_note);
                }
            }
            if found.is_none() {
                let att = root.join("Attachments").join(&clean_target);
                if att.is_file() {
                    found = Some(att);
                }
            }
            found
        }
    }?;

    confine_to_vault(root, &candidate)
}

/// Enforces strict vault confinement (blocks path traversal and hidden dotfiles).
fn confine_to_vault(root: &Path, candidate: &Path) -> Option<PathBuf> {
    let canon_root = root.canonicalize().ok()?;
    let canon_file = candidate.canonicalize().ok()?;
    if !canon_file.starts_with(&canon_root) {
        return None;
    }
    for comp in canon_file.strip_prefix(&canon_root).ok()?.components() {
        if let Component::Normal(seg) = comp {
            if seg.to_string_lossy().starts_with('.') {
                return None;
            }
        }
    }
    Some(canon_file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_per_note_pasted_screenshots_leading_slash_and_blocks_traversal() {
        let tmp = std::env::temp_dir().join(format!("holocron-assets-{}", uuid::Uuid::new_v4()));
        let per_note = tmp.join("Attachments").join("My Note");
        std::fs::create_dir_all(&per_note).unwrap();
        let shot = per_note.join("Pasted image 20261218.png");
        std::fs::write(&shot, b"png").unwrap();

        let attachments = vec!["Attachments/My Note/Pasted image 20261218.png".to_string()];

        // Bare wikilink embed (default per-note screenshot paste!)
        let resolved = resolve_asset_path(&tmp, "embed", "Pasted image 20261218.png", "My Note.md", &attachments);
        assert_eq!(resolved, Some(shot.canonicalize().unwrap()));

        // Leading-slash path (used by MediaView & Inspector thumbnails)
        let leading = resolve_asset_path(&tmp, "embed", "/Attachments/My Note/Pasted image 20261218.png", "", &attachments);
        assert_eq!(leading, Some(shot.canonicalize().unwrap()));

        // Path traversal is strictly blocked
        assert!(resolve_asset_path(&tmp, "relative", "../../Windows/win.ini", "My Note.md", &attachments).is_none());

        let _ = std::fs::remove_dir_all(&tmp);
    }
}

fn parse_range(header_val: &str, total: u64) -> Option<(u64, u64)> {
    let spec = header_val.strip_prefix("bytes=")?;
    let (start_s, end_s) = spec.split_once('-')?;
    if total == 0 {
        return None;
    }
    let start: u64 = start_s.parse().ok()?;
    let end: u64 = if end_s.is_empty() {
        total - 1
    } else {
        end_s.parse::<u64>().ok()?.min(total - 1)
    };
    if start <= end && end < total {
        Some((start, end))
    } else {
        None
    }
}
