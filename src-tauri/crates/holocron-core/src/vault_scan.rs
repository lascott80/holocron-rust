//! Parallel vault directory scanner, mirroring `scanVault()` in `src/main/vault.ts`.

use std::fs;
use std::path::Path;
use std::time::UNIX_EPOCH;

use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use crate::paths;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TreeNode {
    pub path: String,
    pub name: String,
    pub is_dir: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub children: Option<Vec<TreeNode>>,
    pub note_count: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub modified: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created: Option<u64>,
}

#[derive(Debug, Clone, Default)]
pub struct VaultScan {
    pub tree: Vec<TreeNode>,
    pub notes: Vec<String>,
    pub attachments: Vec<String>,
    pub canvases: Vec<String>,
    pub bases: Vec<String>,
}

pub fn scan_vault(root: &Path, with_times: bool) -> VaultScan {
    let mut attachments = Vec::new();
    let tree = walk_dir(root, "", with_times, &mut attachments);

    let mut notes = Vec::new();
    let mut canvases = Vec::new();
    let mut bases = Vec::new();
    flatten_tree(&tree, &mut notes, &mut canvases, &mut bases);
    attachments.sort_by(|a, b| paths::natural_cmp(a, b));

    VaultScan {
        tree,
        notes,
        attachments,
        canvases,
        bases,
    }
}

fn walk_dir(folder: &Path, prefix: &str, with_times: bool, attachments: &mut Vec<String>) -> Vec<TreeNode> {
    let entries: Vec<fs::DirEntry> = match fs::read_dir(folder) {
        Ok(rd) => rd.filter_map(|e| e.ok()).collect(),
        Err(_) => return Vec::new(),
    };

    enum Item {
        Dir { name: String, rel: String, full: std::path::PathBuf },
        File { name: String, rel: String, full: std::path::PathBuf },
    }

    let mut dirs = Vec::new();
    let mut files = Vec::new();

    for entry in entries {
        let name = match entry.file_name().into_string() {
            Ok(n) if !n.starts_with('.') => n,
            _ => continue,
        };
        let full = entry.path();
        let rel = if prefix.is_empty() {
            name.clone()
        } else {
            format!("{prefix}/{name}")
        };
        let Ok(ft) = entry.file_type() else { continue };
        let (is_dir, is_file) = if ft.is_symlink() {
            match fs::metadata(&full) {
                Ok(m) => (m.is_dir(), m.is_file()),
                Err(_) => continue,
            }
        } else {
            (ft.is_dir(), ft.is_file())
        };
        if is_dir {
            dirs.push(Item::Dir { name, rel, full });
        } else if is_file {
            files.push(Item::File { name, rel, full });
        }
    }

    // Parallelize across sibling subdirectories with rayon!
    let dir_results: Vec<(TreeNode, Vec<String>)> = dirs
        .into_par_iter()
        .map(|item| match item {
            Item::Dir { name, rel, full } => {
                let mut sub_attachments = Vec::new();
                let children = walk_dir(&full, &rel, with_times, &mut sub_attachments);
                let note_count: usize = children.iter().map(|c| c.note_count).sum();
                let mut modified = None;
                let mut created = None;
                if with_times {
                    for c in &children {
                        if let Some(m) = c.modified {
                            modified = Some(modified.map_or(m, |cur: u64| cur.max(m)));
                        }
                        if let Some(cr) = c.created {
                            created = Some(created.map_or(cr, |cur: u64| cur.max(cr)));
                        }
                    }
                }
                (
                    TreeNode {
                        path: rel,
                        name,
                        is_dir: true,
                        kind: None,
                        children: Some(children),
                        note_count,
                        modified,
                        created,
                    },
                    sub_attachments,
                )
            }
            Item::File { .. } => unreachable!(),
        })
        .collect();

    let mut nodes = Vec::with_capacity(dir_results.len() + files.len());
    for (dir_node, mut sub_att) in dir_results {
        nodes.push(dir_node);
        attachments.append(&mut sub_att);
    }

    for item in files {
        if let Item::File { name, rel, full } = item {
            if paths::is_note(&name) || paths::is_viewer_file(&name) {
                let kind = if paths::is_canvas(&name) {
                    Some("canvas".to_string())
                } else if paths::is_base(&name) {
                    Some("base".to_string())
                } else {
                    None
                };
                let (modified, created) = if with_times {
                    file_times(&full)
                } else {
                    (None, None)
                };
                nodes.push(TreeNode {
                    name: paths::stem(&name).to_string(),
                    path: rel,
                    is_dir: false,
                    kind,
                    children: None,
                    note_count: usize::from(paths::is_note(&name)),
                    modified,
                    created,
                });
            } else {
                attachments.push(rel);
            }
        }
    }

    nodes.sort_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| paths::natural_cmp(paths::basename(&a.path), paths::basename(&b.path)))
    });

    nodes
}

fn file_times(path: &Path) -> (Option<u64>, Option<u64>) {
    let Ok(meta) = fs::metadata(path) else {
        return (None, None);
    };
    let modified = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as u64);
    let created = meta
        .created()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as u64)
        .or(modified);
    (modified, created)
}

fn flatten_tree(nodes: &[TreeNode], notes: &mut Vec<String>, canvases: &mut Vec<String>, bases: &mut Vec<String>) {
    for node in nodes {
        if node.is_dir {
            if let Some(children) = &node.children {
                flatten_tree(children, notes, canvases, bases);
            }
        } else if node.kind.as_deref() == Some("canvas") {
            canvases.push(node.path.clone());
        } else if node.kind.as_deref() == Some("base") {
            bases.push(node.path.clone());
        } else {
            notes.push(node.path.clone());
        }
    }
}
