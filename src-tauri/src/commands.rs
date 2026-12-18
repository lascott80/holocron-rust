//! Command dispatcher matching `src/main/commands.ts` and editor bridge messages.

use std::fs;
use std::path::PathBuf;

use serde_json::{json, Value};
use tauri::{AppHandle, Manager, State};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;

use holocron_core::paths;
use holocron_core::vault_scan::scan_vault;

use crate::fonts;
use crate::vault::{
    emit_editor_call, now_ms, open_note, open_vault_async, push_state, push_tree, write_atomic,
    OpenDoc, SharedApp,
};

#[tauri::command]
pub async fn holocron_command(
    app: AppHandle,
    state: State<'_, SharedApp>,
    name: String,
    args: Vec<Value>,
) -> Result<Value, String> {
    let shared = state.inner().clone();

    match name.as_str() {
        // ---- App & settings ----
        "getState" => Ok(serde_json::to_value(shared.lock().state_snapshot()).unwrap()),
        "getTree" => {
            let tree = shared
                .lock()
                .vault
                .as_ref()
                .map(|v| v.tree.clone())
                .unwrap_or_default();
            Ok(serde_json::to_value(tree).unwrap())
        }
        "dismissError" => {
            shared.lock().error_message = None;
            push_state(&app, &shared);
            Ok(Value::Null)
        }
        "setSetting" => {
            if let (Some(key), Some(val)) = (args.first().and_then(|v| v.as_str()), args.get(1).cloned()) {
                let mut rt = shared.lock();
                rt.settings.apply_patch(key, val);
                let s = rt.settings.clone();
                rt.store.set("settings", &s);
            }
            push_state(&app, &shared);
            Ok(Value::Null)
        }
        "listFonts" => Ok(serde_json::to_value(fonts::list_installed_fonts()).unwrap()),
        "reportError" => {
            if let Some(msg) = args.first().and_then(|v| v.as_str()) {
                eprintln!("[renderer error] {msg}");
            }
            Ok(Value::Null)
        }
        "quit" => {
            shared.lock().save_all();
            app.exit(0);
            Ok(Value::Null)
        }

        // ---- Vaults ----
        "openVault" => {
            if let Some(root) = args.first().and_then(|v| v.as_str()) {
                open_vault_async(app, shared, root.to_string());
            }
            Ok(Value::Null)
        }
        "openVaultDialog" => {
            let picked = app.dialog().file().set_title("Open Folder as Vault").blocking_pick_folder();
            if let Some(folder) = picked {
                if let Ok(path) = folder.into_path() {
                    open_vault_async(app, shared, path.to_string_lossy().to_string());
                }
            }
            Ok(Value::Null)
        }
        "createVaultDialog" => {
            let picked = app.dialog().file().set_title("Choose Folder for New Vault").blocking_pick_folder();
            if let Some(folder) = picked {
                if let Ok(path) = folder.into_path() {
                    let welcome = path.join("Start Here.md");
                    if !welcome.exists() {
                        let _ = write_atomic(
                            &welcome,
                            "# Welcome to Holocron\n\nThis vault is stored as plain `.md` files on disk.\n",
                        );
                    }
                    open_vault_async(app, shared, path.to_string_lossy().to_string());
                }
            }
            Ok(Value::Null)
        }
        "closeVault" => {
            {
                let mut rt = shared.lock();
                rt.save_all();
                rt.watcher = None;
                rt.vault = None;
            }
            emit_editor_call(&app, "setDocument", vec![json!(""), Value::Null]);
            push_tree(&app, &shared);
            push_state(&app, &shared);
            Ok(Value::Null)
        }
        "forgetVault" => {
            if let Some(root) = args.first().and_then(|v| v.as_str()) {
                let mut rt = shared.lock();
                let lower = root.to_ascii_lowercase();
                rt.recent_vaults.retain(|r| r.to_ascii_lowercase() != lower);
                let recents = rt.recent_vaults.clone();
                rt.store.set("recentVaultPaths", &recents);
            }
            push_state(&app, &shared);
            Ok(Value::Null)
        }
        "showVaultInFolder" => {
            let root = shared.lock().vault.as_ref().map(|v| v.root.clone());
            if let Some(r) = root {
                let _ = app.opener().open_path(r.to_string_lossy().to_string(), None::<&str>);
            }
            Ok(Value::Null)
        }
        "revealInExplorer" => {
            if let Some(rel) = args.first().and_then(|v| v.as_str()) {
                let target = shared.lock().vault.as_ref().map(|v| v.abs(rel));
                if let Some(p) = target {
                    let _ = app.opener().reveal_item_in_dir(p);
                }
            }
            Ok(Value::Null)
        }

        // ---- Notes, Tabs, Navigation ----
        "open" | "select" => {
            if let Some(path) = args.first().and_then(|v| v.as_str()) {
                let new_tab = args.get(1).and_then(|v| v.as_bool()).unwrap_or(false);
                if paths::is_note(path) {
                    open_note(&app, &shared, path, new_tab);
                } else {
                    if let Some(v) = shared.lock().vault.as_mut() {
                        v.selection = Some(path.to_string());
                    }
                    push_state(&app, &shared);
                }
            }
            Ok(Value::Null)
        }
        "newTab" => {
            {
                let mut rt = shared.lock();
                if let Some(v) = rt.vault.as_mut() {
                    let id = uuid::Uuid::new_v4().to_string();
                    v.tabs.push(crate::vault::Tab {
                        id: id.clone(),
                        path: None,
                        pinned: false,
                        back: Vec::new(),
                        forward: Vec::new(),
                    });
                    v.active_tab_id = Some(id);
                }
            }
            emit_editor_call(&app, "setDocument", vec![json!(""), Value::Null]);
            push_state(&app, &shared);
            Ok(Value::Null)
        }
        "selectTab" => {
            let show = {
                let mut rt = shared.lock();
                let Some(v) = rt.vault.as_mut() else { return Ok(Value::Null) };
                if let Some(id) = args.first().and_then(|v| v.as_str()) {
                    if v.tabs.iter().any(|t| t.id == id) {
                        v.active_tab_id = Some(id.to_string());
                        v.active_path().map(|p| {
                            let text = v.documents.get(p).map(|d| d.text.clone()).unwrap_or_default();
                            (Some(p.to_string()), text)
                        })
                    } else {
                        None
                    }
                } else {
                    None
                }
            };
            if let Some((path, text)) = show {
                emit_editor_call(&app, "setDocument", vec![json!(text), json!(path)]);
            } else {
                emit_editor_call(&app, "setDocument", vec![json!(""), Value::Null]);
            }
            push_state(&app, &shared);
            Ok(Value::Null)
        }
        "closeTab" => {
            let next_doc = {
                let mut rt = shared.lock();
                rt.save_all();
                let Some(v) = rt.vault.as_mut() else { return Ok(Value::Null) };
                let target_id = args
                    .first()
                    .and_then(|val| val.as_str())
                    .map(|s| s.to_string())
                    .or_else(|| v.active_tab_id.clone());
                if let Some(id) = target_id {
                    if let Some(pos) = v.tabs.iter().position(|t| t.id == id) {
                        v.tabs.remove(pos);
                        if v.active_tab_id.as_deref() == Some(id.as_str()) {
                            let next = v.tabs.get(pos.saturating_sub(1)).or_else(|| v.tabs.first());
                            v.active_tab_id = next.map(|t| t.id.clone());
                        }
                    }
                }
                v.active_path().map(|p| {
                    let text = v.documents.get(p).map(|d| d.text.clone()).unwrap_or_default();
                    (p.to_string(), text)
                })
            };
            match next_doc {
                Some((p, t)) => emit_editor_call(&app, "setDocument", vec![json!(t), json!(p)]),
                None => emit_editor_call(&app, "setDocument", vec![json!(""), Value::Null]),
            }
            push_state(&app, &shared);
            Ok(Value::Null)
        }
        "goBack" => {
            let next = {
                let mut rt = shared.lock();
                let Some(v) = rt.vault.as_mut() else { return Ok(Value::Null) };
                let active_id = v.active_tab_id.clone();
                if let Some(tab) = active_id.and_then(|id| v.tabs.iter_mut().find(|t| t.id == id)) {
                    if let Some(prev) = tab.back.pop() {
                        if let Some(cur) = tab.path.take() {
                            tab.forward.push(cur);
                        }
                        tab.path = Some(prev.clone());
                        Some(prev)
                    } else {
                        None
                    }
                } else {
                    None
                }
            };
            if let Some(p) = next {
                open_note(&app, &shared, &p, false);
            }
            Ok(Value::Null)
        }
        "goForward" => {
            let next = {
                let mut rt = shared.lock();
                let Some(v) = rt.vault.as_mut() else { return Ok(Value::Null) };
                let active_id = v.active_tab_id.clone();
                if let Some(tab) = active_id.and_then(|id| v.tabs.iter_mut().find(|t| t.id == id)) {
                    if let Some(fwd) = tab.forward.pop() {
                        if let Some(cur) = tab.path.take() {
                            tab.back.push(cur);
                        }
                        tab.path = Some(fwd.clone());
                        Some(fwd)
                    } else {
                        None
                    }
                } else {
                    None
                }
            };
            if let Some(p) = next {
                open_note(&app, &shared, &p, false);
            }
            Ok(Value::Null)
        }
        "save" | "saveAll" => {
            shared.lock().save_all();
            push_state(&app, &shared);
            Ok(Value::Null)
        }
        "createNote" => {
            let folder = args.first().and_then(|v| v.as_str()).unwrap_or("");
            let created = {
                let mut rt = shared.lock();
                let with_times = matches!(rt.settings.file_sort.as_str(), "modified" | "created");
                let Some(v) = rt.vault.as_mut() else { return Ok(Value::Null) };
                let mut n = 0usize;
                let rel = loop {
                    let name = if n == 0 {
                        "Untitled.md".to_string()
                    } else {
                        format!("Untitled {n}.md")
                    };
                    let candidate = if folder.is_empty() {
                        name
                    } else {
                        format!("{}/{name}", folder.trim_end_matches('/'))
                    };
                    if !v.abs(&candidate).exists() {
                        break candidate;
                    }
                    n += 1;
                };
                let abs = v.abs(&rel);
                if write_atomic(&abs, "").is_ok() {
                    let scan = scan_vault(&v.root, with_times);
                    v.tree = scan.tree;
                    v.all_notes = scan.notes;
                    v.tree_revision += 1;
                    let all_paths = v.all_notes.clone();
                    v.index.update_note(&rel, String::new(), &all_paths);
                    v.index_revision += 1;
                    Some(rel)
                } else {
                    None
                }
            };
            if let Some(rel) = created {
                push_tree(&app, &shared);
                open_note(&app, &shared, &rel, false);
                emit_editor_call(&app, "focus", vec![]);
            }
            Ok(Value::Null)
        }
        "createFolder" => {
            let parent = args.first().and_then(|v| v.as_str()).unwrap_or("");
            {
                let mut rt = shared.lock();
                let with_times = matches!(rt.settings.file_sort.as_str(), "modified" | "created");
                if let Some(v) = rt.vault.as_mut() {
                    let mut n = 0usize;
                    let rel = loop {
                        let name = if n == 0 {
                            "New Folder".to_string()
                        } else {
                            format!("New Folder {n}")
                        };
                        let candidate = if parent.is_empty() {
                            name
                        } else {
                            format!("{}/{name}", parent.trim_end_matches('/'))
                        };
                        if !v.abs(&candidate).exists() {
                            break candidate;
                        }
                        n += 1;
                    };
                    if fs::create_dir_all(v.abs(&rel)).is_ok() {
                        let scan = scan_vault(&v.root, with_times);
                        v.tree = scan.tree;
                        v.all_notes = scan.notes;
                        v.tree_revision += 1;
                        v.renaming = Some(rel);
                    }
                }
            }
            push_tree(&app, &shared);
            push_state(&app, &shared);
            Ok(Value::Null)
        }
        "startRenaming" => {
            if let Some(path) = args.first().and_then(|v| v.as_str()) {
                if let Some(v) = shared.lock().vault.as_mut() {
                    v.renaming = Some(path.to_string());
                }
                push_state(&app, &shared);
            }
            Ok(Value::Null)
        }
        "cancelRenaming" => {
            if let Some(v) = shared.lock().vault.as_mut() {
                v.renaming = None;
            }
            push_state(&app, &shared);
            Ok(Value::Null)
        }
        "rename" => {
            if let (Some(old_rel), Some(new_name)) = (
                args.first().and_then(|v| v.as_str()),
                args.get(1).and_then(|v| v.as_str()),
            ) {
                let mut rt = shared.lock();
                let with_times = matches!(rt.settings.file_sort.as_str(), "modified" | "created");
                if let Some(v) = rt.vault.as_mut() {
                    v.renaming = None;
                    let trimmed = new_name.trim();
                    if !trimmed.is_empty() && !trimmed.contains('/') && !trimmed.contains('\\') {
                        let parent = paths::dirname(old_rel);
                        let old_abs = v.abs(old_rel);
                        let is_file = old_abs.is_file();
                        let final_name = if is_file && paths::is_note(old_rel) && !paths::is_note(trimmed) {
                            format!("{trimmed}.md")
                        } else {
                            trimmed.to_string()
                        };
                        let new_rel = if parent.is_empty() {
                            final_name
                        } else {
                            format!("{parent}/{final_name}")
                        };
                        let new_abs = v.abs(&new_rel);
                        if new_rel != old_rel && !new_abs.exists() && fs::rename(&old_abs, &new_abs).is_ok() {
                            if let Some(mut doc) = v.documents.remove(old_rel) {
                                doc.path = new_rel.clone();
                                v.documents.insert(new_rel.clone(), doc);
                            }
                            for tab in &mut v.tabs {
                                if tab.path.as_deref() == Some(old_rel) {
                                    tab.path = Some(new_rel.clone());
                                }
                            }
                            let scan = scan_vault(&v.root, with_times);
                            v.tree = scan.tree;
                            v.all_notes = scan.notes;
                            v.tree_revision += 1;
                        }
                    }
                }
            }
            push_tree(&app, &shared);
            push_state(&app, &shared);
            Ok(Value::Null)
        }
        "requestDeletion" => {
            let paths_arg: Vec<String> = args
                .first()
                .and_then(|v| serde_json::from_value::<Vec<String>>(v.clone()).ok())
                .or_else(|| args.first().and_then(|v| v.as_str()).map(|s| vec![s.to_string()]))
                .unwrap_or_default();
            if !paths_arg.is_empty() {
                if let Some(v) = shared.lock().vault.as_mut() {
                    v.pending_deletion = Some(paths_arg);
                }
                push_state(&app, &shared);
            }
            Ok(Value::Null)
        }
        "cancelDeletion" => {
            if let Some(v) = shared.lock().vault.as_mut() {
                v.pending_deletion = None;
            }
            push_state(&app, &shared);
            Ok(Value::Null)
        }
        "confirmDeletion" => {
            {
                let mut rt = shared.lock();
                let with_times = matches!(rt.settings.file_sort.as_str(), "modified" | "created");
                if let Some(v) = rt.vault.as_mut() {
                    if let Some(items) = v.pending_deletion.take() {
                        for rel in &items {
                            let _ = trash::delete(v.abs(rel));
                            v.documents.remove(rel);
                            v.tabs.retain(|t| t.path.as_deref() != Some(rel.as_str()));
                        }
                        let scan = scan_vault(&v.root, with_times);
                        v.tree = scan.tree;
                        v.all_notes = scan.notes;
                        v.tree_revision += 1;
                        let all_paths = v.all_notes.clone();
                        for rel in &items {
                            v.index.remove_note(rel, &all_paths);
                        }
                        v.index_revision += 1;
                    }
                }
            }
            push_tree(&app, &shared);
            push_state(&app, &shared);
            Ok(Value::Null)
        }

        // ---- Index queries: Search, Quick Open, Inspector, Tags, Tasks, Graph ----
        "search" => {
            let query = args.first().and_then(|v| v.as_str()).unwrap_or("");
            let match_case = args.get(1).and_then(|v| v.as_bool()).unwrap_or(false);
            let use_regex = args.get(2).and_then(|v| v.as_bool()).unwrap_or(false);
            let outcome = shared
                .lock()
                .vault
                .as_ref()
                .map(|v| v.index.search(query, match_case, use_regex))
                .unwrap_or_else(|| holocron_core::vault_index::SearchOutcome {
                    hits: Vec::new(),
                    total_matches: 0,
                    truncated: false,
                    error: None,
                });
            Ok(serde_json::to_value(outcome).unwrap())
        }
        "quickOpenNotes" => {
            let notes = shared
                .lock()
                .vault
                .as_ref()
                .map(|v| v.quick_open_notes())
                .unwrap_or_default();
            Ok(serde_json::to_value(notes).unwrap())
        }
        "noteDetails" => {
            let path = args.first().and_then(|v| v.as_str()).unwrap_or("");
            let details = shared
                .lock()
                .vault
                .as_ref()
                .map(|v| v.note_details(path));
            Ok(serde_json::to_value(details).unwrap())
        }
        "tags" => {
            let tags = shared
                .lock()
                .vault
                .as_ref()
                .map(|v| v.index.tag_counts())
                .unwrap_or_default();
            Ok(serde_json::to_value(tags).unwrap())
        }
        "tasks" => {
            let tasks = shared
                .lock()
                .vault
                .as_ref()
                .map(|v| v.index.all_tasks())
                .unwrap_or_default();
            Ok(serde_json::to_value(tasks).unwrap())
        }
        "graphData" => {
            let data = shared
                .lock()
                .vault
                .as_ref()
                .map(|v| v.index.graph_data())
                .unwrap_or_else(|| holocron_core::vault_index::GraphData {
                    nodes: Vec::new(),
                    edges: Vec::new(),
                });
            Ok(serde_json::to_value(data).unwrap())
        }
        "openExternalLink" => {
            let url = match args.first().and_then(|v| v.as_str()) {
                Some("website") => Some("https://www.lascott.net/"),
                Some("github") => Some("https://github.com/lascott80/holocron-rust"),
                Some("releases") => Some("https://github.com/lascott80/holocron-rust/releases"),
                _ => None,
            };
            if let Some(u) = url {
                let _ = app.opener().open_url(u, None::<&str>);
            }
            Ok(Value::Null)
        }
        "toggleBookmark" => {
            if let Some(path) = args.first().and_then(|v| v.as_str()) {
                let mut rt = shared.lock();
                if let Some(v) = rt.vault.as_mut() {
                    if let Some(pos) = v.bookmarks.iter().position(|b| b == path) {
                        v.bookmarks.remove(pos);
                    } else {
                        v.bookmarks.push(path.to_string());
                    }
                    let key = format!("bookmarks:{}", v.root.to_string_lossy());
                    let bms = v.bookmarks.clone();
                    rt.store.set(key, &bms);
                }
            }
            push_state(&app, &shared);
            Ok(Value::Null)
        }
        "togglePin" => {
            if let Some(id) = args.first().and_then(|v| v.as_str()) {
                if let Some(v) = shared.lock().vault.as_mut() {
                    if let Some(tab) = v.tabs.iter_mut().find(|t| t.id == id) {
                        tab.pinned = !tab.pinned;
                    }
                }
                push_state(&app, &shared);
            }
            Ok(Value::Null)
        }
        "focusPane" | "checkForUpdates" | "reload" => {
            if name == "reload" {
                let root = shared.lock().vault.as_ref().map(|v| v.root.to_string_lossy().to_string());
                if let Some(r) = root {
                    open_vault_async(app, shared, r);
                }
            }
            Ok(Value::Null)
        }
        _ => {
            // Unported commands return null gracefully while migration proceeds incrementally.
            eprintln!("[holocron-rust] command not yet ported: {name}");
            Ok(Value::Null)
        }
    }
}

#[tauri::command]
pub fn holocron_editor_message(
    app: AppHandle,
    state: State<'_, SharedApp>,
    message: Value,
) -> Result<(), String> {
    let shared = state.inner().clone();
    let Some(msg_type) = message.get("type").and_then(|v| v.as_str()) else {
        return Ok(());
    };

    match msg_type {
        "ready" => {
            let (pending, completion) = {
                let mut rt = shared.lock();
                let ready_ms = rt.launched_at.elapsed().as_millis();
                eprintln!("[holocron-rust] editor ready in {ready_ms}ms");
                if let Some(win) = app.get_webview_window("main") {
                    let _ = win.show();
                }
                if let Some(v) = rt.vault.as_mut() {
                    v.editor_ready = true;
                    let pending = v.pending_editor_doc.take().or_else(|| {
                        v.active_path().map(|p| {
                            let text = v.documents.get(p).map(|d| d.text.clone()).unwrap_or_default();
                            (Some(p.to_string()), Some(text))
                        })
                    });
                    (pending, Some(v.completion_data()))
                } else {
                    (None, None)
                }
            };
            if let Some((path, text)) = pending {
                emit_editor_call(&app, "setDocument", vec![json!(text.unwrap_or_default()), json!(path)]);
            }
            if let Some(data) = completion {
                emit_editor_call(&app, "setVaultData", vec![data]);
            }
        }
        "change" => {
            let id = message.get("id").and_then(|v| v.as_str()).unwrap_or("");
            let text = message.get("text").and_then(|v| v.as_str()).unwrap_or("");
            if !id.is_empty() {
                let mut rt = shared.lock();
                if let Some(v) = rt.vault.as_mut() {
                    let abs = v.abs(id);
                    let saved = write_atomic(&abs, text).is_ok();
                    v.documents.insert(
                        id.to_string(),
                        OpenDoc {
                            path: id.to_string(),
                            text: text.to_string(),
                            is_dirty: !saved,
                            last_saved: if saved { Some(now_ms()) } else { None },
                        },
                    );
                    let all_paths = v.all_notes.clone();
                    v.index.update_note(id, text.to_string(), &all_paths);
                    v.index_revision += 1;
                }
            }
            push_state(&app, &shared);
        }
        "openLink" => {
            if let Some(target) = message.get("target").and_then(|v| v.as_str()) {
                let new_tab = message.get("newTab").and_then(|v| v.as_bool()).unwrap_or(false);
                let resolved = shared
                    .lock()
                    .vault
                    .as_ref()
                    .and_then(|v| v.index.resolve_link(target));
                if let Some(path) = resolved {
                    open_note(&app, &shared, &path, new_tab);
                }
            }
        }
        "openURL" => {
            if let Some(url) = message.get("url").and_then(|v| v.as_str()) {
                if url.starts_with("http://") || url.starts_with("https://") || url.starts_with("mailto:") {
                    let _ = app.opener().open_url(url, None::<&str>);
                }
            }
        }
        "embed" => {
            let req_id = message.get("id").cloned().unwrap_or(json!(0));
            let target = message.get("target").and_then(|v| v.as_str()).unwrap_or("");
            let resolved_text = {
                let rt = shared.lock();
                rt.vault.as_ref().and_then(|v| {
                    let path = v.index.resolve_link(target)?;
                    let text = v
                        .documents
                        .get(&path)
                        .map(|d| d.text.clone())
                        .or_else(|| fs::read_to_string(v.abs(&path)).ok())?;
                    Some((path, text))
                })
            };
            match resolved_text {
                Some((path, text)) => emit_editor_call(
                    &app,
                    "resolveEmbed",
                    vec![req_id, json!({ "path": path, "title": paths::stem(&path), "text": text })],
                ),
                None => emit_editor_call(&app, "resolveEmbed", vec![req_id, Value::Null]),
            }
        }
        _ => {}
    }

    Ok(())
}

/// Keeps unused import warning clean when PathBuf is used in future file commands.
#[allow(dead_code)]
fn _path_check(_: PathBuf) {}
