//! Vault CSS snippets loader (`.holocron/snippets/*.css`, REQUIREMENTS §16.11).

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use holocron_core::paths;

use crate::ipc::SnippetView;
use crate::store::FileStore;

pub fn snippets_folder(root: &Path) -> PathBuf {
    root.join(".holocron").join("snippets")
}

pub fn ensure_snippets_folder(root: &Path) -> Option<PathBuf> {
    let dir = snippets_folder(root);
    fs::create_dir_all(&dir).ok()?;
    Some(dir)
}

pub fn load_snippets(root: &Path, store: &FileStore) -> Vec<SnippetView> {
    let dir = snippets_folder(root);
    let Ok(rd) = fs::read_dir(&dir) else {
        return Vec::new();
    };

    let key = format!("snippets:{}", root.to_string_lossy());
    let enabled: HashSet<String> = store
        .get::<Vec<String>>(&key)
        .unwrap_or_default()
        .into_iter()
        .collect();

    let mut list = Vec::new();
    for entry in rd.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(fname) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if !fname.to_ascii_lowercase().ends_with(".css") || fname.starts_with('.') {
            continue;
        }
        let name = fname[..fname.len() - 4].to_string();
        let is_on = enabled.contains(&name);
        let css = if is_on {
            fs::read_to_string(&path).unwrap_or_default()
        } else {
            String::new()
        };
        list.push(SnippetView {
            name,
            enabled: is_on,
            css,
        });
    }
    list.sort_by(|a, b| paths::natural_cmp(&a.name, &b.name));
    list
}

pub fn set_snippet_enabled(root: &Path, store: &mut FileStore, name: &str, enabled: bool) {
    let key = format!("snippets:{}", root.to_string_lossy());
    let mut active: Vec<String> = store.get::<Vec<String>>(&key).unwrap_or_default();
    if enabled {
        if !active.iter().any(|s| s == name) {
            active.push(name.to_string());
        }
    } else {
        active.retain(|s| s != name);
    }
    store.set(key, &active);
}
