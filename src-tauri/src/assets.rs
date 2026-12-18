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
    if let Some(rel) = holocron_core::attachments::resolve_attachment(target, from, attachments) {
        let p = root.join(rel.replace('/', std::path::MAIN_SEPARATOR_STR));
        if p.is_file() {
            return p.canonicalize().ok();
        }
    }
    resolve_confined(root, kind, target, from)
}

pub fn handle_asset_request(vault_root: Option<PathBuf>, request: Request<Vec<u8>>) -> Response<Vec<u8>> {
    let not_found = || {
        Response::builder()
            .status(StatusCode::NOT_FOUND)
            .header(header::CONTENT_TYPE, "text/plain")
            .body(b"Not found".to_vec())
            .unwrap()
    };

    let Some(root) = vault_root else {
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

    let Some(file_path) = resolve_confined(&root, kind, &target, &from) else {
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
    let clean_target = target.replace('\\', "/");
    if clean_target.is_empty() {
        return None;
    }

    let candidate = if kind == "relative" {
        let base_dir = holocron_core::paths::dirname(from);
        let joined = if base_dir.is_empty() {
            root.join(&clean_target)
        } else {
            root.join(base_dir).join(&clean_target)
        };
        if joined.is_file() {
            Some(joined)
        } else {
            Some(root.join(&clean_target))
        }
    } else {
        let direct = root.join(&clean_target);
        if direct.is_file() {
            Some(direct)
        } else {
            // Fall back to searching Attachments/ for bare filenames.
            let att = root.join("Attachments").join(&clean_target);
            if att.is_file() {
                Some(att)
            } else {
                None
            }
        }
    }?;

    // Strict vault confinement (blocks path traversal).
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
