//! Command dispatcher matching `src/main/commands.ts` and editor bridge messages.

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

use chrono::{Duration as ChronoDuration, Local, NaiveDate};
use serde_json::{json, Value};
use tauri::{AppHandle, Manager, State};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;

use holocron_core::daily_notes;
use holocron_core::paths;
use holocron_core::quick_open::{quick_open_search, QuickOpenInput};
use holocron_core::tag_tree;
use holocron_core::vault_scan::scan_vault;

use crate::fonts;
use crate::snippets;
use crate::vault::{
    emit_editor_call, file_stat_ms, now_ms, open_note, open_vault_async, push_state, push_tree,
    write_atomic, OpenDoc, SharedApp, Tab,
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
        // ---- App & Settings ----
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
        "reloadSnippets" => {
            {
                let mut rt = shared.lock();
                if let Some(root) = rt.vault.as_ref().map(|v| v.root.clone()) {
                    let loaded = snippets::load_snippets(&root, &rt.store);
                    if let Some(v) = rt.vault.as_mut() {
                        v.snippets = loaded;
                    }
                }
            }
            push_state(&app, &shared);
            Ok(Value::Null)
        }
        "setSnippetEnabled" => {
            if let (Some(snippet_name), Some(enabled)) = (
                args.first().and_then(|v| v.as_str()),
                args.get(1).and_then(|v| v.as_bool()),
            ) {
                let mut rt = shared.lock();
                if let Some(root) = rt.vault.as_ref().map(|v| v.root.clone()) {
                    snippets::set_snippet_enabled(&root, &mut rt.store, snippet_name, enabled);
                    let loaded = snippets::load_snippets(&root, &rt.store);
                    if let Some(v) = rt.vault.as_mut() {
                        v.snippets = loaded;
                    }
                }
            }
            push_state(&app, &shared);
            Ok(Value::Null)
        }
        "openSnippetsFolder" => {
            let folder = shared
                .lock()
                .vault
                .as_ref()
                .and_then(|v| snippets::ensure_snippets_folder(&v.root));
            if let Some(dir) = folder {
                let _ = app.opener().open_path(dir.to_string_lossy().to_string(), None::<&str>);
            }
            Ok(Value::Null)
        }
        "aboutInfo" => Ok(json!({
            "version": env!("CARGO_PKG_VERSION"),
            "tauri": tauri::VERSION,
            "rust": "Rust + Tauri v2",
            "electron": format!("Tauri {}", tauri::VERSION),
            "chrome": "WebView2",
            "node": "Native Rust",
            "os": format!("{} ({})", std::env::consts::OS, std::env::consts::ARCH),
        })),
        "openAboutLink" | "openExternalLink" => {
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
        "reportError" => {
            if let Some(msg) = args.first().and_then(|v| v.as_str()) {
                eprintln!("[renderer error] {msg}");
            }
            Ok(Value::Null)
        }
        "showMainWindow" => {
            if let Some(win) = app.get_webview_window("main") {
                let _ = win.unminimize();
                let _ = win.show();
                let _ = win.set_focus();
            }
            Ok(Value::Null)
        }
        "quit" | "quitApp" => {
            shared.lock().save_all();
            app.exit(0);
            Ok(Value::Null)
        }
        "dismissToast" | "pauseToast" | "resumeToast" | "runToastAction" => {
            if name == "dismissToast" {
                if let Some(v) = shared.lock().vault.as_mut() {
                    v.toast = None;
                }
                push_state(&app, &shared);
            }
            Ok(Value::Null)
        }
        "copyToClipboard" => {
            if let Some(text) = args.first().and_then(|v| v.as_str()) {
                if let Ok(mut cb) = arboard::Clipboard::new() {
                    let _ = cb.set_text(text.to_string());
                }
                if let Some(msg) = args.get(1).and_then(|v| v.as_str()) {
                    if let Some(v) = shared.lock().vault.as_mut() {
                        v.show_toast(msg, false);
                    }
                    push_state(&app, &shared);
                }
            }
            Ok(Value::Null)
        }
        "writeClipboard" => {
            if let (Some(plain), Some(html)) = (
                args.first().and_then(|v| v.as_str()),
                args.get(1).and_then(|v| v.as_str()),
            ) {
                if let Ok(mut cb) = arboard::Clipboard::new() {
                    let _ = cb.set_html(html.to_string(), Some(plain.to_string()));
                    return Ok(json!(true));
                }
            }
            Ok(json!(false))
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
        "showInFolder" | "revealInExplorer" => {
            if let Some(target) = args.first().and_then(|v| v.as_str()) {
                let path = {
                    let rt = shared.lock();
                    if PathBuf::from(target).is_absolute() {
                        Some(PathBuf::from(target))
                    } else {
                        rt.vault.as_ref().map(|v| v.abs(target))
                    }
                };
                if let Some(p) = path {
                    let _ = app.opener().reveal_item_in_dir(p);
                }
            }
            Ok(Value::Null)
        }

        // ---- Notes, Tabs, Navigation ----
        "open" => {
            if let Some(path) = args.first().and_then(|v| v.as_str()) {
                let new_tab = args.get(1).and_then(|v| v.as_bool()).unwrap_or(false);
                if paths::is_note(path) || paths::is_viewer_file(path) {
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
        "openLink" => {
            if let Some(target) = args.first().and_then(|v| v.as_str()) {
                let new_tab = args.get(1).and_then(|v| v.as_bool()).unwrap_or(false);
                let resolved = shared
                    .lock()
                    .vault
                    .as_ref()
                    .and_then(|v| v.index.resolve_link(target));
                if let Some(path) = resolved {
                    open_note(&app, &shared, &path, new_tab);
                } else {
                    // Create note for unresolved link target.
                    let created = create_named_note(&shared, target);
                    if let Some(rel) = created {
                        push_tree(&app, &shared);
                        open_note(&app, &shared, &rel, new_tab);
                    }
                }
            }
            Ok(Value::Null)
        }
        "select" => {
            let sel = args.first().and_then(|v| v.as_str()).map(|s| s.to_string());
            if let Some(p) = sel.clone() {
                if paths::is_note(&p) || paths::is_viewer_file(&p) {
                    open_note(&app, &shared, &p, false);
                    return Ok(Value::Null);
                }
            }
            if let Some(v) = shared.lock().vault.as_mut() {
                v.selection = sel;
            }
            push_state(&app, &shared);
            Ok(Value::Null)
        }
        "newTab" => {
            {
                let mut rt = shared.lock();
                if let Some(v) = rt.vault.as_mut() {
                    let id = uuid::Uuid::new_v4().to_string();
                    v.tabs.push(Tab {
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
        "activateTab" | "selectTab" => {
            if let Some(id) = args.first().and_then(|v| v.as_str()) {
                activate_tab_by_id(&app, &shared, id);
            }
            Ok(Value::Null)
        }
        "selectTabNumber" => {
            let num = args.first().and_then(|v| v.as_u64()).unwrap_or(1) as usize;
            let id = {
                let rt = shared.lock();
                rt.vault.as_ref().and_then(|v| {
                    if num == 9 {
                        v.tabs.last().map(|t| t.id.clone())
                    } else if num >= 1 {
                        v.tabs.get(num - 1).map(|t| t.id.clone())
                    } else {
                        None
                    }
                })
            };
            if let Some(tab_id) = id {
                activate_tab_by_id(&app, &shared, &tab_id);
            }
            Ok(Value::Null)
        }
        "nextTab" | "previousTab" => {
            let delta: isize = if name == "nextTab" { 1 } else { -1 };
            let target_id = {
                let rt = shared.lock();
                rt.vault.as_ref().and_then(|v| {
                    if v.tabs.len() < 2 {
                        return None;
                    }
                    let cur = v
                        .active_tab_id
                        .as_deref()
                        .and_then(|id| v.tabs.iter().position(|t| t.id == id))
                        .unwrap_or(0);
                    let len = v.tabs.len() as isize;
                    let next = ((cur as isize + delta).rem_euclid(len)) as usize;
                    v.tabs.get(next).map(|t| t.id.clone())
                })
            };
            if let Some(id) = target_id {
                activate_tab_by_id(&app, &shared, &id);
            }
            Ok(Value::Null)
        }
        "closeTab" | "closeActiveTab" => {
            let next_doc = {
                let mut rt = shared.lock();
                rt.save_all();
                let Some(v) = rt.vault.as_mut() else { return Ok(Value::Null) };
                let target_id = if name == "closeActiveTab" {
                    v.active_tab_id.clone()
                } else {
                    args.first()
                        .and_then(|val| val.as_str())
                        .map(|s| s.to_string())
                        .or_else(|| v.active_tab_id.clone())
                };
                if let Some(id) = target_id {
                    if let Some(pos) = v.tabs.iter().position(|t| t.id == id && !t.pinned) {
                        v.tabs.remove(pos);
                        if v.active_tab_id.as_deref() == Some(id.as_str()) {
                            let next = v.tabs.get(pos.saturating_sub(1)).or_else(|| v.tabs.first());
                            v.active_tab_id = next.map(|t| t.id.clone());
                        }
                    }
                }
                active_note_payload(v)
            };
            sync_editor_to_payload(&app, next_doc);
            push_state(&app, &shared);
            Ok(Value::Null)
        }
        "closeOtherTabs" => {
            if let Some(keep_id) = args.first().and_then(|v| v.as_str()) {
                let next_doc = {
                    let mut rt = shared.lock();
                    rt.save_all();
                    let Some(v) = rt.vault.as_mut() else { return Ok(Value::Null) };
                    v.tabs.retain(|t| t.id == keep_id || t.pinned);
                    v.active_tab_id = Some(keep_id.to_string());
                    active_note_payload(v)
                };
                sync_editor_to_payload(&app, next_doc);
                push_state(&app, &shared);
            }
            Ok(Value::Null)
        }
        "closeTabsToTheRight" => {
            if let Some(anchor_id) = args.first().and_then(|v| v.as_str()) {
                let next_doc = {
                    let mut rt = shared.lock();
                    rt.save_all();
                    let Some(v) = rt.vault.as_mut() else { return Ok(Value::Null) };
                    if let Some(idx) = v.tabs.iter().position(|t| t.id == anchor_id) {
                        let mut i = 0;
                        v.tabs.retain(|t| {
                            let keep = i <= idx || t.pinned;
                            i += 1;
                            keep
                        });
                        if !v.tabs.iter().any(|t| Some(t.id.as_str()) == v.active_tab_id.as_deref()) {
                            v.active_tab_id = Some(anchor_id.to_string());
                        }
                    }
                    active_note_payload(v)
                };
                sync_editor_to_payload(&app, next_doc);
                push_state(&app, &shared);
            }
            Ok(Value::Null)
        }
        "moveTab" => {
            if let (Some(id), Some(target_id)) = (
                args.first().and_then(|v| v.as_str()),
                args.get(1).and_then(|v| v.as_str()),
            ) {
                if let Some(v) = shared.lock().vault.as_mut() {
                    if let (Some(from), Some(to)) = (
                        v.tabs.iter().position(|t| t.id == id),
                        v.tabs.iter().position(|t| t.id == target_id),
                    ) {
                        let item = v.tabs.remove(from);
                        v.tabs.insert(to, item);
                    }
                }
                push_state(&app, &shared);
            }
            Ok(Value::Null)
        }
        "togglePinTab" | "togglePin" => {
            if let Some(id) = args.first().and_then(|v| v.as_str()) {
                if let Some(v) = shared.lock().vault.as_mut() {
                    if let Some(pos) = v.tabs.iter().position(|t| t.id == id) {
                        let pinned = !v.tabs[pos].pinned;
                        v.tabs[pos].pinned = pinned;
                        // Keep pinned tabs grouped on the left.
                        let tab = v.tabs.remove(pos);
                        let pin_end = v.tabs.iter().take_while(|t| t.pinned).count();
                        v.tabs.insert(pin_end, tab);
                    }
                }
                push_state(&app, &shared);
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
        "moveBookmark" => {
            if let (Some(path), Some(target)) = (
                args.first().and_then(|v| v.as_str()),
                args.get(1).and_then(|v| v.as_str()),
            ) {
                let mut rt = shared.lock();
                if let Some(v) = rt.vault.as_mut() {
                    if let (Some(from), Some(to)) = (
                        v.bookmarks.iter().position(|b| b == path),
                        v.bookmarks.iter().position(|b| b == target),
                    ) {
                        let item = v.bookmarks.remove(from);
                        v.bookmarks.insert(to, item);
                        let key = format!("bookmarks:{}", v.root.to_string_lossy());
                        let bms = v.bookmarks.clone();
                        rt.store.set(key, &bms);
                    }
                }
            }
            push_state(&app, &shared);
            Ok(Value::Null)
        }
        "goBack" => {
            let next = {
                let mut rt = shared.lock();
                let Some(v) = rt.vault.as_mut() else { return Ok(Value::Null) };
                let active_id = v.active_tab_id.clone();
                active_id
                    .and_then(|id| v.tabs.iter_mut().find(|t| t.id == id))
                    .and_then(|tab| {
                        let prev = tab.back.pop()?;
                        if let Some(cur) = tab.path.take() {
                            tab.forward.push(cur);
                        }
                        tab.path = Some(prev.clone());
                        Some(prev)
                    })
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
                active_id
                    .and_then(|id| v.tabs.iter_mut().find(|t| t.id == id))
                    .and_then(|tab| {
                        let fwd = tab.forward.pop()?;
                        if let Some(cur) = tab.path.take() {
                            tab.back.push(cur);
                        }
                        tab.path = Some(fwd.clone());
                        Some(fwd)
                    })
            };
            if let Some(p) = next {
                open_note(&app, &shared, &p, false);
            }
            Ok(Value::Null)
        }
        "reveal" => {
            if let Some(path) = args.first().and_then(|v| v.as_str()) {
                let line = args.get(1).and_then(|v| v.as_u64()).unwrap_or(1);
                let from = args.get(2).and_then(|v| v.as_u64()).unwrap_or(0);
                let to = args.get(3).and_then(|v| v.as_u64()).unwrap_or(0);
                open_note(&app, &shared, path, false);
                emit_editor_call(&app, "reveal", vec![json!(line), json!(from), json!(to)]);
            }
            Ok(Value::Null)
        }
        "scrollToLine" => {
            let line = args.first().and_then(|v| v.as_u64()).unwrap_or(1);
            emit_editor_call(&app, "scrollToLine", vec![json!(line)]);
            Ok(Value::Null)
        }
        "save" | "saveAll" => {
            shared.lock().save_all();
            push_state(&app, &shared);
            Ok(Value::Null)
        }

        // ---- File CRUD, Rename & Move (with Link Rewriting) ----
        "createNote" => {
            let folder = args.first().and_then(|v| v.as_str()).unwrap_or("");
            let created = create_untitled_note(&shared, folder, "");
            if let Some(rel) = created {
                push_tree(&app, &shared);
                open_note(&app, &shared, &rel, false);
                emit_editor_call(&app, "focus", vec![]);
            }
            Ok(Value::Null)
        }
        "createNoteNamed" => {
            if let Some(note_name) = args.first().and_then(|v| v.as_str()) {
                let new_tab = args.get(1).and_then(|v| v.as_bool()).unwrap_or(false);
                if let Some(rel) = create_named_note(&shared, note_name) {
                    push_tree(&app, &shared);
                    open_note(&app, &shared, &rel, new_tab);
                    emit_editor_call(&app, "focus", vec![]);
                }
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
                        let folder_name = if n == 0 {
                            "New Folder".to_string()
                        } else {
                            format!("New Folder {n}")
                        };
                        let candidate = if parent.is_empty() {
                            folder_name
                        } else {
                            format!("{}/{folder_name}", parent.trim_end_matches('/'))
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
            let target = args.first().and_then(|v| v.as_str()).map(|s| s.to_string());
            if let Some(v) = shared.lock().vault.as_mut() {
                v.renaming = target;
            }
            push_state(&app, &shared);
            Ok(Value::Null)
        }
        "cancelRenaming" => {
            if let Some(v) = shared.lock().vault.as_mut() {
                v.renaming = None;
            }
            push_state(&app, &shared);
            Ok(Value::Null)
        }
        "commitRename" | "rename" => {
            if let (Some(old_rel), Some(new_name)) = (
                args.first().and_then(|v| v.as_str()),
                args.get(1).and_then(|v| v.as_str()),
            ) {
                let mut moved_active: Option<(String, String)> = None;
                {
                    let mut rt = shared.lock();
                    let with_times = matches!(rt.settings.file_sort.as_str(), "modified" | "created");
                    let update_links = rt.settings.update_links_on_move;
                    let keep_history = rt.settings.keep_history;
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
                                        if Some(tab.id.as_str()) == v.active_tab_id.as_deref() {
                                            moved_active = Some((old_rel.to_string(), new_rel.clone()));
                                        }
                                    }
                                }
                                let scan = scan_vault(&v.root, with_times);
                                v.tree = scan.tree;
                                v.all_notes = scan.notes;
                                v.tree_revision += 1;
                                if is_file && paths::is_note(&new_rel) {
                                    if let Some(text) = v.index.texts.remove(old_rel) {
                                        let all = v.all_notes.clone();
                                        v.index.notes.remove(old_rel);
                                        v.index.update_note(&new_rel, text, &all);
                                        v.index_revision += 1;
                                    }
                                    if update_links {
                                        let n = v.rewrite_vault_links(old_rel, &new_rel, keep_history);
                                        if n > 0 {
                                            v.show_toast(
                                                format!("Updated links in {n} note{}", if n == 1 { "" } else { "s" }),
                                                false,
                                            );
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                if let Some((old_p, new_p)) = moved_active {
                    emit_editor_call(&app, "setDocumentId", vec![json!(old_p), json!(new_p)]);
                }
                push_tree(&app, &shared);
                push_state(&app, &shared);
            }
            Ok(Value::Null)
        }
        "move" => {
            let items: Vec<String> = args
                .first()
                .and_then(|v| serde_json::from_value(v.clone()).ok())
                .unwrap_or_default();
            let dest_folder = args.get(1).and_then(|v| v.as_str()).unwrap_or("").trim_matches('/');
            if !items.is_empty() {
                {
                    let mut rt = shared.lock();
                    let with_times = matches!(rt.settings.file_sort.as_str(), "modified" | "created");
                    let update_links = rt.settings.update_links_on_move;
                    let keep_history = rt.settings.keep_history;
                    if let Some(v) = rt.vault.as_mut() {
                        let mut link_moves = Vec::new();
                        for old_rel in &items {
                            let base = paths::basename(old_rel);
                            let new_rel = if dest_folder.is_empty() {
                                base.to_string()
                            } else {
                                format!("{dest_folder}/{base}")
                            };
                            if new_rel == *old_rel {
                                continue;
                            }
                            let old_abs = v.abs(old_rel);
                            let new_abs = v.abs(&new_rel);
                            if new_abs.exists() {
                                continue;
                            }
                            if let Some(parent) = new_abs.parent() {
                                let _ = fs::create_dir_all(parent);
                            }
                            if fs::rename(&old_abs, &new_abs).is_ok() {
                                if let Some(mut doc) = v.documents.remove(old_rel) {
                                    doc.path = new_rel.clone();
                                    v.documents.insert(new_rel.clone(), doc);
                                }
                                for tab in &mut v.tabs {
                                    if tab.path.as_deref() == Some(old_rel.as_str()) {
                                        tab.path = Some(new_rel.clone());
                                    }
                                }
                                if paths::is_note(&new_rel) {
                                    link_moves.push((old_rel.clone(), new_rel));
                                }
                            }
                        }
                        let scan = scan_vault(&v.root, with_times);
                        v.tree = scan.tree;
                        v.all_notes = scan.notes;
                        v.tree_revision += 1;
                        for (old_p, new_p) in link_moves {
                            if let Some(text) = v.index.texts.remove(&old_p) {
                                let all = v.all_notes.clone();
                                v.index.notes.remove(&old_p);
                                v.index.update_note(&new_p, text, &all);
                            }
                            if update_links {
                                v.rewrite_vault_links(&old_p, &new_p, keep_history);
                            }
                        }
                        v.index_revision += 1;
                    }
                }
                push_tree(&app, &shared);
                push_state(&app, &shared);
            }
            Ok(Value::Null)
        }
        "duplicate" => {
            if let Some(src_rel) = args.first().and_then(|v| v.as_str()) {
                let created = {
                    let mut rt = shared.lock();
                    let with_times = matches!(rt.settings.file_sort.as_str(), "modified" | "created");
                    rt.vault.as_mut().and_then(|v| {
                        let text = fs::read_to_string(v.abs(src_rel)).ok()?;
                        let parent = paths::dirname(src_rel);
                        let stem_name = paths::stem(src_rel);
                        let mut n = 1usize;
                        let new_rel = loop {
                            let cand = if n == 1 {
                                format!("{stem_name} Copy.md")
                            } else {
                                format!("{stem_name} Copy {n}.md")
                            };
                            let rel = if parent.is_empty() { cand } else { format!("{parent}/{cand}") };
                            if !v.abs(&rel).exists() {
                                break rel;
                            }
                            n += 1;
                        };
                        write_atomic(&v.abs(&new_rel), &text).ok()?;
                        let scan = scan_vault(&v.root, with_times);
                        v.tree = scan.tree;
                        v.all_notes = scan.notes;
                        v.tree_revision += 1;
                        let all = v.all_notes.clone();
                        v.index.update_note(&new_rel, text, &all);
                        v.index_revision += 1;
                        Some(new_rel)
                    })
                };
                if let Some(rel) = created {
                    push_tree(&app, &shared);
                    open_note(&app, &shared, &rel, true);
                }
            }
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
            let next_doc = {
                let mut rt = shared.lock();
                let with_times = matches!(rt.settings.file_sort.as_str(), "modified" | "created");
                rt.vault.as_mut().and_then(|v| {
                    if let Some(items) = v.pending_deletion.take() {
                        for rel in &items {
                            let _ = trash::delete(v.abs(rel));
                            v.documents.remove(rel);
                            v.tabs.retain(|t| t.path.as_deref() != Some(rel.as_str()));
                        }
                        if !v.tabs.iter().any(|t| Some(t.id.as_str()) == v.active_tab_id.as_deref()) {
                            v.active_tab_id = v.tabs.first().map(|t| t.id.clone());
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
                    active_note_payload(v)
                })
            };
            sync_editor_to_payload(&app, next_doc);
            push_tree(&app, &shared);
            push_state(&app, &shared);
            Ok(Value::Null)
        }

        // ---- Daily Notes & Templates ----
        "openDailyNote" => {
            let today = Local::now().date_naive();
            open_daily_for(&app, &shared, today, false);
            Ok(Value::Null)
        }
        "openDailyNoteFor" => {
            let year = args.first().and_then(|v| v.as_i64()).unwrap_or(2026) as i32;
            let month0 = args.get(1).and_then(|v| v.as_u64()).unwrap_or(0) as u32;
            let day = args.get(2).and_then(|v| v.as_u64()).unwrap_or(1) as u32;
            let new_tab = args.get(3).and_then(|v| v.as_bool()).unwrap_or(false);
            if let Some(date) = NaiveDate::from_ymd_opt(year, month0 + 1, day) {
                open_daily_for(&app, &shared, date, new_tab);
            }
            Ok(Value::Null)
        }
        "dailyNotesInMonth" => {
            let year = args.first().and_then(|v| v.as_i64()).unwrap_or(2026) as i32;
            let month0 = args.get(1).and_then(|v| v.as_u64()).unwrap_or(0) as u32;
            let days = {
                let rt = shared.lock();
                rt.vault
                    .as_ref()
                    .map(|v| {
                        daily_notes::daily_notes_in_month(
                            &v.all_notes,
                            year,
                            month0,
                            &rt.settings.daily_note_folder,
                            &rt.settings.daily_note_format,
                        )
                    })
                    .unwrap_or_default()
            };
            Ok(serde_json::to_value(days).unwrap())
        }
        "openAdjacentDailyNote" => {
            let dir = args.first().and_then(|v| v.as_i64()).unwrap_or(1);
            let today = Local::now().date_naive();
            let target = today + ChronoDuration::days(if dir < 0 { -1 } else { 1 });
            open_daily_for(&app, &shared, target, false);
            Ok(Value::Null)
        }
        "insertTemplate" => {
            if let Some(tpl_path) = args.first().and_then(|v| v.as_str()) {
                let rendered = {
                    let rt = shared.lock();
                    rt.vault.as_ref().and_then(|v| {
                        let raw = fs::read_to_string(v.abs(tpl_path)).ok()?;
                        let title = v.active_path().map(paths::stem).unwrap_or("Untitled");
                        let today = Local::now().date_naive();
                        Some(daily_notes::render_placeholders(
                            &raw,
                            title,
                            today,
                            &rt.settings.daily_note_format,
                        ))
                    })
                };
                if let Some(body) = rendered {
                    emit_editor_call(&app, "insertAtCursor", vec![json!(body)]);
                }
            }
            Ok(Value::Null)
        }
        "createNoteFromTemplate" => {
            if let (Some(tpl_path), Some(note_name)) = (
                args.first().and_then(|v| v.as_str()),
                args.get(1).and_then(|v| v.as_str()),
            ) {
                let created = {
                    let mut rt = shared.lock();
                    let fmt = rt.settings.daily_note_format.clone();
                    let with_times = matches!(rt.settings.file_sort.as_str(), "modified" | "created");
                    rt.vault.as_mut().and_then(|v| {
                        let raw = fs::read_to_string(v.abs(tpl_path)).unwrap_or_default();
                        let clean = note_name.trim().trim_end_matches(".md");
                        let title = if clean.is_empty() { "Untitled" } else { clean };
                        let rel = format!("{title}.md");
                        let rendered = daily_notes::render_placeholders(&raw, title, Local::now().date_naive(), &fmt);
                        write_atomic(&v.abs(&rel), &rendered).ok()?;
                        let scan = scan_vault(&v.root, with_times);
                        v.tree = scan.tree;
                        v.all_notes = scan.notes;
                        v.tree_revision += 1;
                        let all = v.all_notes.clone();
                        v.index.update_note(&rel, rendered, &all);
                        v.index_revision += 1;
                        Some(rel)
                    })
                };
                if let Some(rel) = created {
                    push_tree(&app, &shared);
                    open_note(&app, &shared, &rel, false);
                }
            }
            Ok(Value::Null)
        }

        // ---- Index, Search, Quick Open, Tags, Tasks, Graph ----
        "details" | "noteDetails" => {
            let path = args.first().and_then(|v| v.as_str()).unwrap_or("");
            let details = shared.lock().vault.as_ref().map(|v| v.note_details(path));
            Ok(serde_json::to_value(details).unwrap())
        }
        "allTags" | "tags" => {
            let tags = shared
                .lock()
                .vault
                .as_ref()
                .map(|v| v.index.tag_counts())
                .unwrap_or_default();
            Ok(serde_json::to_value(tags).unwrap())
        }
        "tagTree" => {
            let sort_by_name = args.first().and_then(|v| v.as_str()) == Some("name");
            let tree = {
                let rt = shared.lock();
                rt.vault
                    .as_ref()
                    .map(|v| {
                        let counts = v.index.tag_counts();
                        let note_tags: Vec<Vec<String>> = v
                            .index
                            .notes
                            .values()
                            .map(|info| info.tags.clone())
                            .collect();
                        tag_tree::build_tag_tree(&counts, sort_by_name, &note_tags)
                    })
                    .unwrap_or_default()
            };
            Ok(serde_json::to_value(tree).unwrap())
        }
        "expandedTags" => {
            let list = shared
                .lock()
                .vault
                .as_ref()
                .map(|v| v.expanded_tags.clone())
                .unwrap_or_default();
            Ok(serde_json::to_value(list).unwrap())
        }
        "setExpandedTags" => {
            let list: Vec<String> = args
                .first()
                .and_then(|v| serde_json::from_value(v.clone()).ok())
                .unwrap_or_default();
            let mut rt = shared.lock();
            if let Some(v) = rt.vault.as_mut() {
                v.expanded_tags = list.clone();
                let key = format!("expandedTags:{}", v.root.to_string_lossy());
                rt.store.set(key, &list);
            }
            Ok(Value::Null)
        }
        "renameTag" => {
            if let (Some(from), Some(to)) = (
                args.first().and_then(|v| v.as_str()),
                args.get(1).and_then(|v| v.as_str()),
            ) {
                let mut changed_notes = 0usize;
                let mut active_refresh: Option<(String, String)> = None;
                {
                    let mut rt = shared.lock();
                    let keep_history = rt.settings.keep_history;
                    if let Some(v) = rt.vault.as_mut() {
                        let paths_all = v.all_notes.clone();
                        let active = v.active_path().map(|s| s.to_string());
                        for p in &paths_all {
                            let text = v
                                .documents
                                .get(p)
                                .map(|d| d.text.clone())
                                .or_else(|| v.index.texts.get(p).cloned())
                                .or_else(|| fs::read_to_string(v.abs(p)).ok());
                            if let Some(t) = text {
                                if let Some(updated) = tag_tree::rename_tag_in_text(&t, from, to) {
                                    if write_atomic(&v.abs(p), &updated).is_ok() {
                                        if keep_history {
                                            v.history.record(p, &updated);
                                        }
                                        if let Some(doc) = v.documents.get_mut(p) {
                                            doc.text = updated.clone();
                                            doc.is_dirty = false;
                                        }
                                        if active.as_deref() == Some(p.as_str()) {
                                            active_refresh = Some((p.clone(), updated.clone()));
                                        }
                                        v.index.update_note(p, updated, &paths_all);
                                        changed_notes += 1;
                                    }
                                }
                            }
                        }
                        if changed_notes > 0 {
                            v.index_revision += 1;
                            v.show_toast(
                                format!("Renamed tag in {changed_notes} note{}", if changed_notes == 1 { "" } else { "s" }),
                                false,
                            );
                        }
                    }
                }
                if let Some((p, text)) = active_refresh {
                    emit_editor_call(&app, "setDocument", vec![json!(text), json!(p)]);
                }
                push_state(&app, &shared);
                return Ok(json!(changed_notes));
            }
            Ok(json!(0))
        }
        "notesTagged" => {
            let tag = args.first().and_then(|v| v.as_str()).unwrap_or("");
            let notes = shared
                .lock()
                .vault
                .as_ref()
                .map(|v| v.index.notes_tagged_with(tag))
                .unwrap_or_default();
            Ok(serde_json::to_value(notes).unwrap())
        }
        "allTasks" | "tasks" => {
            let include_done = args.first().and_then(|v| v.as_bool()).unwrap_or(true);
            let tag = args.get(1).and_then(|v| v.as_str());
            let tasks = shared
                .lock()
                .vault
                .as_ref()
                .map(|v| v.index.all_tasks_filtered(include_done, tag))
                .unwrap_or_default();
            Ok(serde_json::to_value(tasks).unwrap())
        }
        "toggleTask" => {
            if let (Some(path), Some(line_no)) = (
                args.first().and_then(|v| v.as_str()),
                args.get(1).and_then(|v| v.as_u64()),
            ) {
                let refreshed = {
                    let mut rt = shared.lock();
                    let keep_history = rt.settings.keep_history;
                    rt.vault.as_mut().and_then(|v| {
                        let text = v
                            .documents
                            .get(path)
                            .map(|d| d.text.clone())
                            .or_else(|| fs::read_to_string(v.abs(path)).ok())?;
                        let mut lines: Vec<String> = text.split('\n').map(|s| s.to_string()).collect();
                        let idx = (line_no as usize).saturating_sub(1);
                        let line = lines.get_mut(idx)?;
                        if line.contains("[ ] ") {
                            *line = line.replacen("[ ] ", "[x] ", 1);
                        } else if line.contains("[x] ") {
                            *line = line.replacen("[x] ", "[ ] ", 1);
                        } else if line.contains("[X] ") {
                            *line = line.replacen("[X] ", "[ ] ", 1);
                        } else {
                            return None;
                        }
                        let updated = lines.join("\n");
                        write_atomic(&v.abs(path), &updated).ok()?;
                        if keep_history {
                            v.history.record(path, &updated);
                        }
                        if let Some(doc) = v.documents.get_mut(path) {
                            doc.text = updated.clone();
                            doc.is_dirty = false;
                            doc.last_saved = Some(now_ms());
                        }
                        let all = v.all_notes.clone();
                        v.index.update_note(path, updated.clone(), &all);
                        v.index_revision += 1;
                        if v.active_path() == Some(path) {
                            Some((path.to_string(), updated))
                        } else {
                            None
                        }
                    })
                };
                if let Some((p, text)) = refreshed {
                    emit_editor_call(&app, "setDocument", vec![json!(text), json!(p)]);
                }
                push_state(&app, &shared);
            }
            Ok(Value::Null)
        }
        "search" => {
            let query = args.first().and_then(|v| v.as_str()).unwrap_or("");
            let match_case = args.get(1).and_then(|v| v.as_bool()).unwrap_or(false);
            let use_regex = args.get(2).and_then(|v| v.as_bool()).unwrap_or(false);
            let outcome = shared
                .lock()
                .vault
                .as_ref()
                .map(|v| v.index.search(query, match_case, use_regex, 20))
                .unwrap_or_else(|| holocron_core::vault_index::SearchOutcome {
                    hits: Vec::new(),
                    total_matches: 0,
                    truncated: false,
                    error: None,
                });
            Ok(serde_json::to_value(outcome).unwrap())
        }
        "runQuery" => {
            let query = args.first().and_then(|v| v.as_str()).unwrap_or("");
            let outcome = shared
                .lock()
                .vault
                .as_ref()
                .map(|v| v.index.search(query, false, false, 3))
                .unwrap_or_else(|| holocron_core::vault_index::SearchOutcome {
                    hits: Vec::new(),
                    total_matches: 0,
                    truncated: false,
                    error: None,
                });
            let hits: Vec<Value> = outcome
                .hits
                .iter()
                .map(|h| {
                    json!({
                        "path": h.path,
                        "title": h.title,
                        "folder": paths::dirname(&h.path),
                        "lines": h.lines,
                    })
                })
                .collect();
            Ok(json!({
                "hits": hits,
                "total": outcome.hits.len(),
                "truncated": outcome.truncated,
                "error": outcome.error,
            }))
        }
        "quickOpen" => {
            let query = args.first().and_then(|v| v.as_str()).unwrap_or("");
            let limit = args.get(1).and_then(|v| v.as_u64()).unwrap_or(30) as usize;
            let hits = {
                let rt = shared.lock();
                rt.vault
                    .as_ref()
                    .map(|v| {
                        let empty: Vec<String> = Vec::new();
                        let inputs: Vec<QuickOpenInput<'_>> = v
                            .all_notes
                            .iter()
                            .map(|p| {
                                let info = v.index.notes.get(p);
                                QuickOpenInput {
                                    path: p.as_str(),
                                    aliases: info.map(|i| i.aliases.as_slice()).unwrap_or(&empty),
                                    tags: info.map(|i| i.tags.as_slice()).unwrap_or(&empty),
                                }
                            })
                            .collect();
                        quick_open_search(&inputs, &v.recent_notes, query, limit)
                    })
                    .unwrap_or_default()
            };
            Ok(serde_json::to_value(hits).unwrap())
        }
        "noteTimes" => {
            let paths_arg: Vec<String> = args
                .first()
                .and_then(|v| serde_json::from_value(v.clone()).ok())
                .unwrap_or_default();
            let map: HashMap<String, Value> = {
                let rt = shared.lock();
                if let Some(v) = rt.vault.as_ref() {
                    paths_arg
                        .into_iter()
                        .filter_map(|p| {
                            let (created, modified) = file_stat_ms(&v.abs(&p));
                            Some((p, json!({ "created": created, "modified": modified })))
                        })
                        .collect()
                } else {
                    HashMap::new()
                }
            };
            Ok(serde_json::to_value(map).unwrap())
        }
        "notePreview" => {
            let file = args.first().and_then(|v| v.as_str()).unwrap_or("");
            let max_lines = args.get(1).and_then(|v| v.as_u64()).unwrap_or(20) as usize;
            let preview = {
                let rt = shared.lock();
                rt.vault.as_ref().and_then(|v| {
                    let text = v
                        .index
                        .texts
                        .get(file)
                        .cloned()
                        .or_else(|| fs::read_to_string(v.abs(file)).ok())?;
                    Some(text.lines().take(max_lines).collect::<Vec<_>>().join("\n"))
                })
            };
            Ok(serde_json::to_value(preview).unwrap())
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

        // ---- Canvas & Bases ----
        "readCanvas" | "readBase" => {
            let rel = args.first().and_then(|v| v.as_str()).unwrap_or("");
            let text = shared
                .lock()
                .vault
                .as_ref()
                .and_then(|v| fs::read_to_string(v.abs(rel)).ok());
            Ok(serde_json::to_value(text).unwrap())
        }
        "writeBase" => {
            if let (Some(rel), Some(text)) = (
                args.first().and_then(|v| v.as_str()),
                args.get(1).and_then(|v| v.as_str()),
            ) {
                if let Some(v) = shared.lock().vault.as_mut() {
                    let _ = write_atomic(&v.abs(rel), text);
                    v.base_revision += 1;
                }
                push_state(&app, &shared);
            }
            Ok(Value::Null)
        }

        // ---- Version History (HIS-02…HIS-04) ----
        "noteHistory" => {
            let path = args.first().and_then(|v| v.as_str()).unwrap_or("");
            let versions = shared
                .lock()
                .vault
                .as_ref()
                .map(|v| v.history.list(path))
                .unwrap_or_default();
            Ok(serde_json::to_value(versions).unwrap())
        }
        "historyText" => {
            let path = args.first().and_then(|v| v.as_str()).unwrap_or("");
            let id = args.get(1).and_then(|v| v.as_str()).unwrap_or("");
            let text = shared
                .lock()
                .vault
                .as_ref()
                .and_then(|v| v.history.read(path, id));
            Ok(serde_json::to_value(text).unwrap())
        }
        "restoreVersion" => {
            if let (Some(path), Some(id)) = (
                args.first().and_then(|v| v.as_str()),
                args.get(1).and_then(|v| v.as_str()),
            ) {
                let restored = {
                    let mut rt = shared.lock();
                    rt.vault.as_mut().and_then(|v| {
                        let text = v.history.read(path, id)?;
                        write_atomic(&v.abs(path), &text).ok()?;
                        v.history.record(path, &text);
                        v.documents.insert(
                            path.to_string(),
                            OpenDoc {
                                path: path.to_string(),
                                text: text.clone(),
                                is_dirty: false,
                                last_saved: Some(now_ms()),
                            },
                        );
                        let all = v.all_notes.clone();
                        v.index.update_note(path, text.clone(), &all);
                        v.index_revision += 1;
                        v.show_toast("Restored version", false);
                        Some(text)
                    })
                };
                if let Some(text) = restored {
                    emit_editor_call(&app, "setDocument", vec![json!(text), json!(path)]);
                    push_state(&app, &shared);
                }
            }
            Ok(Value::Null)
        }
        "historySize" => {
            let bytes = shared
                .lock()
                .vault
                .as_ref()
                .map(|v| v.history.total_size())
                .unwrap_or(0);
            Ok(json!(bytes))
        }
        "clearHistory" => {
            if let Some(v) = shared.lock().vault.as_mut() {
                v.history.clear();
                v.show_toast("Cleared version history", false);
            }
            push_state(&app, &shared);
            Ok(Value::Null)
        }

        // ---- Misc no-op / stubbed commands ----
        "focusPane" | "checkForUpdates" | "reload" | "cursor" => {
            if name == "reload" {
                let root = shared.lock().vault.as_ref().map(|v| v.root.to_string_lossy().to_string());
                if let Some(r) = root {
                    open_vault_async(app, shared, r);
                }
            }
            Ok(Value::Null)
        }
        _ => {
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
                        v.active_path()
                            .filter(|p| paths::is_note(p))
                            .map(|p| {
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
                let keep_history = rt.settings.keep_history;
                if let Some(v) = rt.vault.as_mut() {
                    let abs = v.abs(id);
                    let saved = write_atomic(&abs, text).is_ok();
                    if saved && keep_history {
                        v.history.record(id, text);
                    }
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
                } else if let Some(rel) = create_named_note(&shared, target) {
                    push_tree(&app, &shared);
                    open_note(&app, &shared, &rel, new_tab);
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

// ---- Helpers ----

fn active_note_payload(v: &crate::vault::Vault) -> Option<(String, String)> {
    let p = v.active_path()?;
    if !paths::is_note(p) {
        return None;
    }
    let text = v
        .documents
        .get(p)
        .map(|d| d.text.clone())
        .or_else(|| fs::read_to_string(v.abs(p)).ok())
        .unwrap_or_default();
    Some((p.to_string(), text))
}

fn sync_editor_to_payload(app: &AppHandle, payload: Option<(String, String)>) {
    match payload {
        Some((p, t)) => emit_editor_call(app, "setDocument", vec![json!(t), json!(p)]),
        None => emit_editor_call(app, "setDocument", vec![json!(""), Value::Null]),
    }
}

fn activate_tab_by_id(app: &AppHandle, shared: &SharedApp, id: &str) {
    let payload = {
        let mut rt = shared.lock();
        let Some(v) = rt.vault.as_mut() else { return };
        if v.tabs.iter().any(|t| t.id == id) {
            v.active_tab_id = Some(id.to_string());
            active_note_payload(v)
        } else {
            return;
        }
    };
    sync_editor_to_payload(app, payload);
    push_state(app, shared);
}

fn create_untitled_note(shared: &SharedApp, folder: &str, initial_text: &str) -> Option<String> {
    let mut rt = shared.lock();
    let with_times = matches!(rt.settings.file_sort.as_str(), "modified" | "created");
    let v = rt.vault.as_mut()?;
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
    write_atomic(&v.abs(&rel), initial_text).ok()?;
    let scan = scan_vault(&v.root, with_times);
    v.tree = scan.tree;
    v.all_notes = scan.notes;
    v.tree_revision += 1;
    let all_paths = v.all_notes.clone();
    v.index.update_note(&rel, initial_text.to_string(), &all_paths);
    v.index_revision += 1;
    Some(rel)
}

fn create_named_note(shared: &SharedApp, raw_name: &str) -> Option<String> {
    let clean = raw_name.trim().replace('\\', "/").trim_matches('/').to_string();
    if clean.is_empty() {
        return None;
    }
    let rel = if paths::is_note(&clean) {
        clean
    } else {
        format!("{clean}.md")
    };
    let mut rt = shared.lock();
    let with_times = matches!(rt.settings.file_sort.as_str(), "modified" | "created");
    let v = rt.vault.as_mut()?;
    let abs = v.abs(&rel);
    if !abs.exists() {
        let content = format!("# {}\n\n", paths::stem(&rel));
        write_atomic(&abs, &content).ok()?;
        let scan = scan_vault(&v.root, with_times);
        v.tree = scan.tree;
        v.all_notes = scan.notes;
        v.tree_revision += 1;
        let all_paths = v.all_notes.clone();
        v.index.update_note(&rel, content, &all_paths);
        v.index_revision += 1;
    }
    Some(rel)
}

fn open_daily_for(app: &AppHandle, shared: &SharedApp, date: NaiveDate, new_tab: bool) {
    let (rel, created_new) = {
        let mut rt = shared.lock();
        let folder = rt.settings.daily_note_folder.clone();
        let format = rt.settings.daily_note_format.clone();
        let tpl_path = rt.settings.daily_note_template.clone();
        let with_times = matches!(rt.settings.file_sort.as_str(), "modified" | "created");
        let Some(v) = rt.vault.as_mut() else { return };
        let rel = daily_notes::daily_note_path(date, &folder, &format);
        let abs = v.abs(&rel);
        if abs.exists() {
            (rel, false)
        } else {
            let title = paths::stem(&rel).to_string();
            let content = if !tpl_path.is_empty() {
                fs::read_to_string(v.abs(&tpl_path))
                    .map(|raw| daily_notes::render_placeholders(&raw, &title, date, &format))
                    .unwrap_or_else(|_| format!("# {title}\n\n"))
            } else {
                format!("# {title}\n\n")
            };
            if write_atomic(&abs, &content).is_err() {
                return;
            }
            let scan = scan_vault(&v.root, with_times);
            v.tree = scan.tree;
            v.all_notes = scan.notes;
            v.tree_revision += 1;
            let all_paths = v.all_notes.clone();
            v.index.update_note(&rel, content, &all_paths);
            v.index_revision += 1;
            (rel, true)
        }
    };
    if created_new {
        push_tree(app, shared);
    }
    open_note(app, shared, &rel, new_tab);
}
