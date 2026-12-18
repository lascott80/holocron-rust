//! Command dispatcher matching `src/main/commands.ts` and editor bridge messages.

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

use base64::Engine;
use chrono::{Duration as ChronoDuration, Local, NaiveDate};
use serde_json::{json, Value};
use tauri::{AppHandle, Manager, State};
use tauri_plugin_autostart::ManagerExt;
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;

use holocron_core::attachment_usage::{
    self, AttachmentCleanupItem, AttachmentConfirmView, AttachmentLogEntry, AttachmentMove,
    UNUSED_FOLDER,
};
use holocron_core::attachments;
use holocron_core::auto_title;
use holocron_core::daily_notes;
use holocron_core::heading_links;
use holocron_core::layout::{Layout, MAIN_PANE};
use holocron_core::mentions;
use holocron_core::paths;
use holocron_core::properties::{self, PropertyEditValue};
use holocron_core::quick_open::{quick_open_search, QuickOpenInput};
use holocron_core::sync_conflicts;
use holocron_core::tag_tree;
use holocron_core::vault_scan::scan_vault;
use holocron_core::vault_search;

use crate::assets;
use crate::capture;
use crate::exporter;
use crate::fonts;
use crate::ipc::Workspace;
use crate::jump_list;
use crate::launch_args::LaunchArgs;
use crate::log;
use crate::media_index;
use crate::page_title;
use crate::snippets;
use crate::spellcheck;
use crate::updater;
use crate::vault::{
    emit_editor_call, emit_editor_call_pane, file_stat_ms, now_ms, open_note, open_vault_async,
    push_state, push_tree, spawn_media_reindex, write_atomic, OpenDoc, PendingAttachmentOp,
    SharedApp, Tab, ToastAction,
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
                let (updated_settings, key_owned) = {
                    let mut rt = shared.lock();
                    rt.settings.apply_patch(key, val);
                    let s = rt.settings.clone();
                    rt.store.set("settings", &s);
                    (s, key.to_string())
                };
                match key_owned.as_str() {
                    "quickCaptureEnabled" | "quickCaptureShortcut" => {
                        capture::register_capture_shortcut(&app, &shared, false);
                    }
                    "spellCheck" | "spellCheckLanguages" => {
                        let sp = spellcheck::spelling_view(&updated_settings);
                        shared.lock().spelling = sp;
                    }
                    "launchAtLogin" => {
                        let autolaunch = app.autolaunch();
                        if updated_settings.launch_at_login {
                            let _ = autolaunch.enable();
                        } else {
                            let _ = autolaunch.disable();
                        }
                    }
                    "appearance" | "darkTheme" | "lightTheme" => {
                        let is_dark = shared.lock().is_dark();
                        if let Some(win) = app.get_webview_window("main") {
                            crate::apply_window_theme(&win, is_dark);
                        }
                    }
                    _ => {}
                }
            }
            push_state(&app, &shared);
            Ok(Value::Null)
        }
        // ---- Quick Capture, Export (HTML/PDF/Print), Spellcheck ----
        "quickCapture" => {
            capture::show_capture_window(&app, &shared);
            Ok(Value::Null)
        }
        "captureInfo" => Ok(capture::capture_info(&shared)),
        "captureSave" => {
            let text = args.first().and_then(|v| v.as_str()).unwrap_or("");
            let target = args.get(1).and_then(|v| v.as_str()).unwrap_or("daily");
            Ok(capture::save_capture(&app, &shared, text, target))
        }
        "captureHide" => {
            let discard = args.first().and_then(|v| v.as_bool()).unwrap_or(false);
            capture::hide_capture_window(&app, &shared, discard);
            Ok(Value::Null)
        }
        "suspendCaptureShortcut" => {
            let suspended = args.first().and_then(|v| v.as_bool()).unwrap_or(false);
            capture::register_capture_shortcut(&app, &shared, suspended);
            Ok(Value::Null)
        }
        "exportNote" => {
            let format = args.first().and_then(|v| v.as_str()).unwrap_or("pdf").to_string();
            let html = args.get(1).and_then(|v| v.as_str()).unwrap_or("").to_string();
            let title = shared
                .lock()
                .vault
                .as_ref()
                .and_then(|v| v.active_path().map(|p| paths::stem(p).to_string()))
                .unwrap_or_else(|| "Note".to_string());
            let app_exp = app.clone();
            let title_exp = title.clone();
            let fmt_exp = format.clone();
            let res = tauri::async_runtime::spawn_blocking(move || {
                exporter::export_note(&app_exp, &fmt_exp, &html, &title_exp)
            })
            .await
            .map_err(|e| e.to_string())?;
            match res {
                Ok(Some(file)) => {
                    if let Some(v) = shared.lock().vault.as_mut() {
                        v.show_toast_with_action(
                            format!("Exported “{title}” as {}", format.to_uppercase()),
                            "Show in Folder",
                            ToastAction::RevealFile(file),
                            false,
                        );
                    }
                    push_state(&app, &shared);
                }
                Ok(None) => {}
                Err(err) => {
                    shared.lock().error_message = Some(format!("Couldn’t export “{title}”: {err}"));
                    push_state(&app, &shared);
                }
            }
            Ok(Value::Null)
        }
        "addToDictionary" => {
            let word = args.first().and_then(|v| v.as_str()).unwrap_or("");
            let langs = shared.lock().spelling.active.clone();
            Ok(json!(spellcheck::add_word_to_dictionary(word, &langs)))
        }
        "removeFromDictionary" => {
            let word = args.first().and_then(|v| v.as_str()).unwrap_or("");
            let langs = shared.lock().spelling.active.clone();
            Ok(json!(spellcheck::remove_word_from_dictionary(word, &langs)))
        }
        "spellSuggestions" => {
            let word = args.first().and_then(|v| v.as_str()).unwrap_or("");
            let (enabled, langs) = {
                let rt = shared.lock();
                (rt.settings.spell_check, rt.spelling.active.clone())
            };
            if !enabled {
                return Ok(json!({ "misspelled": false, "suggestions": [] }));
            }
            match spellcheck::check_and_suggest(word, &langs) {
                Some(suggestions) => Ok(json!({ "misspelled": true, "suggestions": suggestions })),
                None => Ok(json!({ "misspelled": false, "suggestions": [] })),
            }
        }
        "replaceMisspelling" => {
            if let Some(word) = args.first().and_then(|v| v.as_str()) {
                emit_editor_call(&app, "insertAtCursor", vec![json!(word)]);
            }
            Ok(Value::Null)
        }
        "editAction" => {
            if let Some(action) = args.first().and_then(|v| v.as_str()) {
                if let Some(win) = app.get_webview_window("main") {
                    let js = match action {
                        "undo" => "document.execCommand('undo')",
                        "redo" => "document.execCommand('redo')",
                        "cut" => "document.execCommand('cut')",
                        "copy" => "document.execCommand('copy')",
                        "paste" | "pasteAndMatchStyle" => "document.execCommand('paste')",
                        "selectAll" => "document.execCommand('selectAll')",
                        _ => "",
                    };
                    if !js.is_empty() {
                        let _ = win.eval(js);
                    }
                }
            }
            Ok(Value::Null)
        }
        "copyImageAt" => {
            if let Some(src) = args.first().and_then(|v| v.as_str()) {
                let raw_bytes: Option<Vec<u8>> = if let Some((kind, target, from)) = assets::parse_asset_url(src) {
                    let resolved = {
                        let rt = shared.lock();
                        rt.vault.as_ref().and_then(|v| {
                            assets::resolve_asset_path(&v.root, &kind, &target, &from, &v.attachments)
                        })
                    };
                    resolved.and_then(|p| fs::read(p).ok())
                } else if let Some(b64) = src.split_once(";base64,").map(|(_, d)| d) {
                    base64::engine::general_purpose::STANDARD.decode(b64).ok()
                } else {
                    None
                };

                if let Some(bytes) = raw_bytes {
                    if let Ok(decoded) = image::load_from_memory(&bytes) {
                        let rgba = decoded.to_rgba8();
                        let (w, h) = rgba.dimensions();
                        if let Ok(mut cb) = arboard::Clipboard::new() {
                            let img_data = arboard::ImageData {
                                width: w as usize,
                                height: h as usize,
                                bytes: std::borrow::Cow::Owned(rgba.into_raw()),
                            };
                            let _ = cb.set_image(img_data);
                        }
                    }
                }
            }
            Ok(Value::Null)
        }
        "showLogsFolder" => {
            let dir = log::logs_folder();
            let _ = fs::create_dir_all(&dir);
            let _ = app.opener().open_path(dir.to_string_lossy().to_string(), None::<&str>);
            Ok(Value::Null)
        }
        // ---- Updates (GitHub Releases) ----
        "checkForUpdates" => {
            updater::check_for_updates(app, shared, true);
            Ok(Value::Null)
        }
        "downloadUpdate" => {
            updater::download_update(app, shared);
            Ok(Value::Null)
        }
        "installUpdate" => {
            updater::install_update(&app, &shared);
            Ok(Value::Null)
        }
        "skipUpdate" => {
            if let Some(ver) = args.first().and_then(|v| v.as_str()) {
                updater::skip_update(&app, &shared, ver);
            }
            Ok(Value::Null)
        }
        "dismissUpdate" => {
            updater::dismiss_update(&app, &shared);
            Ok(Value::Null)
        }
        "openReleasePage" => {
            let ver = args.first().and_then(|v| v.as_str());
            let url = updater::release_page_url(ver);
            let _ = app.opener().open_url(url, None::<&str>);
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
                log::error(&format!("Renderer: {}", &msg[..msg.len().min(4000)]));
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
        "dismissToast" | "pauseToast" | "resumeToast" => {
            if name == "dismissToast" {
                if let Some(v) = shared.lock().vault.as_mut() {
                    v.toast = None;
                    v.toast_action = None;
                }
                push_state(&app, &shared);
            }
            Ok(Value::Null)
        }
        "runToastAction" => {
            let action = {
                let mut rt = shared.lock();
                rt.vault.as_mut().and_then(|v| {
                    v.toast = None;
                    v.toast_action.take()
                })
            };
            if let Some(ToastAction::RevealFile(path)) = action {
                let _ = app.opener().reveal_item_in_dir(path);
            }
            push_state(&app, &shared);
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
                if paths::is_note(path) || paths::is_viewer_file(path) || media_index::media_tab_kind(path).is_some() {
                    open_note(&app, &shared, path, new_tab);
                } else {
                    let abs_file = shared.lock().vault.as_ref().map(|v| v.abs(path));
                    if let Some(f) = abs_file {
                        if f.is_file() {
                            let _ = app.opener().open_path(f.to_string_lossy().to_string(), None::<&str>);
                            return Ok(Value::Null);
                        }
                    }
                    if let Some(v) = shared.lock().vault.as_mut() {
                        v.selection = Some(path.to_string());
                    }
                    push_state(&app, &shared);
                }
            }
            Ok(Value::Null)
        }
        "openExternalFile" => {
            if let Some(path) = args.first().and_then(|v| v.as_str()) {
                let abs_file = shared.lock().vault.as_ref().map(|v| v.abs(path));
                if let Some(f) = abs_file {
                    if f.is_file() {
                        let _ = app.opener().open_path(f.to_string_lossy().to_string(), None::<&str>);
                    }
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
                if paths::is_note(path) || paths::is_viewer_file(path) {
                    open_note(&app, &shared, path, false);
                    emit_editor_call(&app, "reveal", vec![json!(line), json!(from), json!(to)]);
                } else if media_index::media_tab_kind(path).is_some() {
                    open_note(&app, &shared, path, false);
                } else if let Some(abs_file) = shared.lock().vault.as_ref().map(|v| v.abs(path)) {
                    if abs_file.is_file() {
                        let _ = app.opener().open_path(abs_file.to_string_lossy().to_string(), None::<&str>);
                    }
                }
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
                                    }
                                }
                                v.record_rename(old_rel, &new_rel);
                                moved_active = Some((old_rel.to_string(), new_rel.clone()));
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
                    emit_rename_document(&app, &shared, &old_p, &new_p);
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
                let mut renamed_notes: Vec<(String, String)> = Vec::new();
                {
                    let mut rt = shared.lock();
                    let with_times = matches!(rt.settings.file_sort.as_str(), "modified" | "created");
                    let update_links = rt.settings.update_links_on_move;
                    let keep_history = rt.settings.keep_history;
                    if let Some(v) = rt.vault.as_mut() {
                        let mut link_moves = Vec::new();
                        for old_rel in &items {
                            let external = PathBuf::from(old_rel);
                            if external.is_absolute() && external.is_file() {
                                // External file dropped from Windows Explorer into a sidebar folder: copy it in.
                                let fname = external.file_name().and_then(|n| n.to_str()).unwrap_or("File");
                                let (base, ext) = attachments::sanitize_attachment_name(fname, "File");
                                let dest_rel = unique_vault_path(&v.root, dest_folder, &base, &ext);
                                let dest_abs = v.abs(&dest_rel);
                                if let Some(parent) = dest_abs.parent() {
                                    let _ = fs::create_dir_all(parent);
                                }
                                let _ = fs::copy(&external, &dest_abs);
                                continue;
                            }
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
                                v.record_rename(old_rel, &new_rel);
                                if paths::is_note(&new_rel) {
                                    renamed_notes.push((old_rel.clone(), new_rel.clone()));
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
                for (old_p, new_p) in renamed_notes {
                    emit_rename_document(&app, &shared, &old_p, &new_p);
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
                                disk_base: text.clone(),
                                is_dirty: false,
                                last_saved: Some(now_ms()),
                                conflict: None,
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

        // ---- Attachments, Images, Replace, Mentions, Properties, Bases, Composer, Page Titles ----
        "importFiles" => {
            let files: Vec<String> = args
                .first()
                .and_then(|v| serde_json::from_value(v.clone()).ok())
                .unwrap_or_default();
            let note_path = args.get(1).and_then(|v| v.as_str()).map(|s| s.to_string());
            let links = import_files_into_vault(&app, &shared, &files, note_path.as_deref());
            Ok(serde_json::to_value(links).unwrap())
        }
        "pickAttachments" => {
            let note_path = args.first().and_then(|v| v.as_str()).map(|s| s.to_string());
            let picked = app.dialog().file().set_title("Attach Files").blocking_pick_files();
            let files: Vec<String> = picked
                .unwrap_or_default()
                .into_iter()
                .filter_map(|f| f.into_path().ok().map(|p| p.to_string_lossy().to_string()))
                .collect();
            let links = import_files_into_vault(&app, &shared, &files, note_path.as_deref());
            Ok(serde_json::to_value(links).unwrap())
        }
        "saveAttachmentData" => {
            let name = args.first().and_then(|v| v.as_str()).unwrap_or("");
            let mime = args.get(1).and_then(|v| v.as_str()).unwrap_or("image/png");
            let b64 = args.get(2).and_then(|v| v.as_str()).unwrap_or("");
            let note_path = args.get(3).and_then(|v| v.as_str());
            let link = save_pasted_attachment(&app, &shared, name, mime, b64, note_path);
            Ok(serde_json::to_value(link).unwrap())
        }
        "renameAttachment" => {
            let from_rel = args.first().and_then(|v| v.as_str()).unwrap_or("");
            let raw_new = args.get(1).and_then(|v| v.as_str()).unwrap_or("");
            let renamed = rename_vault_attachment(&app, &shared, from_rel, raw_new);
            Ok(serde_json::to_value(renamed).unwrap())
        }
        "openImage" => {
            if let Some(src) = args.first().and_then(|v| v.as_str()) {
                if src.starts_with("http://") && !src.starts_with("http://holocron-asset.localhost/")
                    || src.starts_with("https://") && !src.starts_with("https://holocron-asset.localhost/")
                {
                    let _ = app.opener().open_url(src, None::<&str>);
                } else if let Some((kind, target, from)) = assets::parse_asset_url(src) {
                    let resolved = {
                        let rt = shared.lock();
                        rt.vault.as_ref().and_then(|v| {
                            assets::resolve_asset_path(&v.root, &kind, &target, &from, &v.attachments)
                        })
                    };
                    if let Some(file) = resolved {
                        let _ = app.opener().open_path(file.to_string_lossy().to_string(), None::<&str>);
                    }
                }
            }
            Ok(Value::Null)
        }
        "showAssetInFolder" => {
            if let Some(src) = args.first().and_then(|v| v.as_str()) {
                if let Some((kind, target, from)) = assets::parse_asset_url(src) {
                    let resolved = {
                        let rt = shared.lock();
                        rt.vault.as_ref().and_then(|v| {
                            assets::resolve_asset_path(&v.root, &kind, &target, &from, &v.attachments)
                        })
                    };
                    if let Some(file) = resolved {
                        let _ = app.opener().reveal_item_in_dir(file);
                    }
                }
            }
            Ok(Value::Null)
        }
        "resolveAssetPath" => {
            let out = args
                .first()
                .and_then(|v| v.as_str())
                .and_then(assets::parse_asset_url)
                .and_then(|(_kind, target, from)| {
                    let rt = shared.lock();
                    rt.vault
                        .as_ref()
                        .and_then(|v| attachments::resolve_attachment(&target, &from, &v.attachments))
                });
            Ok(serde_json::to_value(out).unwrap())
        }
        "openAttachment" => {
            if let Some(rel) = args.first().and_then(|v| v.as_str()) {
                let new_tab = args.get(1).and_then(|v| v.as_bool()).unwrap_or(true);
                if media_index::media_tab_kind(rel).is_some() {
                    open_note(&app, &shared, rel, new_tab);
                } else {
                    let target = shared.lock().vault.as_ref().map(|v| v.abs(rel));
                    if let Some(p) = target {
                        if p.exists() {
                            let _ = app.opener().open_path(p.to_string_lossy().to_string(), None::<&str>);
                        }
                    }
                }
            }
            Ok(Value::Null)
        }
        "relatedNotes" => {
            let path = args.first().and_then(|v| v.as_str()).unwrap_or("");
            let limit = args.get(1).and_then(|v| v.as_u64()).unwrap_or(6) as usize;
            let related = {
                let rt = shared.lock();
                rt.vault
                    .as_ref()
                    .map(|v| v.index.related_notes(path, limit))
                    .unwrap_or_default()
            };
            Ok(serde_json::to_value(related).unwrap())
        }
        "vaultHealth" => {
            let payload = {
                let rt = shared.lock();
                if let Some(v) = rt.vault.as_ref() {
                    let core = v.index.vault_health();
                    let mut large: Vec<Value> = v
                        .attachments
                        .iter()
                        .filter_map(|rel| {
                            let size = fs::metadata(v.abs(rel)).ok()?.len();
                            Some((size, rel))
                        })
                        .collect::<Vec<_>>()
                        .into_iter()
                        .map(|(size, rel)| {
                            json!({
                                "path": rel,
                                "name": paths::basename(rel),
                                "size": size,
                                "kind": media_index::media_tab_kind(rel).unwrap_or("other"),
                            })
                        })
                        .collect();
                    large.sort_by(|a, b| {
                        let sa = a.get("size").and_then(|v| v.as_u64()).unwrap_or(0);
                        let sb = b.get("size").and_then(|v| v.as_u64()).unwrap_or(0);
                        sb.cmp(&sa)
                    });
                    large.truncate(15);
                    json!({
                        "brokenLinks": core.broken_links,
                        "orphans": core.orphans,
                        "duplicateTitles": core.duplicate_titles,
                        "largestAttachments": large,
                        "noteCount": core.note_count,
                        "attachmentCount": v.attachments.len(),
                        "indexedMediaCount": v.index.attachment_texts.len(),
                    })
                } else {
                    Value::Null
                }
            };
            Ok(payload)
        }
        "getAttachmentText" => {
            let rel = args.first().and_then(|v| v.as_str()).unwrap_or("").to_string();
            if rel.is_empty() {
                return Ok(Value::Null);
            }
            let cached = {
                let rt = shared.lock();
                rt.vault
                    .as_ref()
                    .and_then(|v| v.index.attachment_texts.get(&rel).cloned())
            };
            if let Some(txt) = cached {
                return Ok(json!(txt));
            }
            let target = shared.lock().vault.as_ref().map(|v| (v.root.clone(), v.abs(&rel)));
            let Some((root, abs)) = target else {
                return Ok(Value::Null);
            };
            let rel_bg = rel.clone();
            let extracted = tauri::async_runtime::spawn_blocking(move || {
                media_index::extract_attachment_text(&rel_bg, &abs)
            })
            .await
            .ok()
            .flatten();
            if let Some(ref txt) = extracted {
                let mut rt = shared.lock();
                if let Some(v) = rt.vault.as_mut() {
                    if v.root == root {
                        v.index.attachment_texts.insert(rel, txt.clone());
                        v.index.rebuild_trigram();
                        v.index_revision += 1;
                    }
                }
            }
            Ok(serde_json::to_value(extracted).unwrap())
        }
        "reIndexMedia" => {
            spawn_media_reindex(app, shared, true);
            Ok(Value::Null)
        }
        "quickOpenHeadings" => {
            let query = args.first().and_then(|v| v.as_str()).unwrap_or("");
            let limit = args.get(1).and_then(|v| v.as_u64()).unwrap_or(30) as usize;
            let hits = shared
                .lock()
                .vault
                .as_ref()
                .map(|v| v.index.search_headings(query, limit))
                .unwrap_or_default();
            Ok(serde_json::to_value(hits).unwrap())
        }
        "quickOpenMedia" => {
            let query = args.first().and_then(|v| v.as_str()).unwrap_or("").trim();
            let limit = args.get(1).and_then(|v| v.as_u64()).unwrap_or(12) as usize;
            let hits: Vec<Value> = {
                let rt = shared.lock();
                let Some(v) = rt.vault.as_ref() else {
                    return Ok(json!([]));
                };
                let mut scored: Vec<(f64, Value)> = v
                    .attachments
                    .iter()
                    .filter_map(|rel| {
                        let kind = media_index::media_tab_kind(rel)?;
                        let name = paths::basename(rel);
                        if query.is_empty() {
                            return Some((
                                0.0,
                                json!({
                                    "path": rel,
                                    "name": name,
                                    "kind": kind,
                                    "indices": [],
                                    "hasText": v.index.attachment_texts.contains_key(rel),
                                }),
                            ));
                        }
                        let m = holocron_core::quick_open::fuzzy_match(query, name)
                            .or_else(|| holocron_core::quick_open::fuzzy_match(query, rel))?;
                        Some((
                            m.score,
                            json!({
                                "path": rel,
                                "name": name,
                                "kind": kind,
                                "indices": m.indices,
                                "hasText": v.index.attachment_texts.contains_key(rel),
                            }),
                        ))
                    })
                    .collect();
                scored.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
                scored.truncate(limit);
                scored.into_iter().map(|(_, v)| v).collect()
            };
            Ok(Value::Array(hits))
        }
        "setAlwaysOnTop" => {
            let on = args.first().and_then(|v| v.as_bool()).unwrap_or(false);
            let label = args.get(1).and_then(|v| v.as_str()).unwrap_or("main");
            if let Some(win) = app.get_webview_window(label) {
                let _ = win.set_always_on_top(on);
            }
            if label == "main" {
                shared.lock().always_on_top = on;
                push_state(&app, &shared);
            }
            Ok(json!(on))
        }
        "replaceInVault" => {
            let query = args.first().and_then(|v| v.as_str()).unwrap_or("");
            let replacement = args.get(1).and_then(|v| v.as_str()).unwrap_or("");
            let match_case = args.get(2).and_then(|v| v.as_bool()).unwrap_or(false);
            let use_regex = args.get(3).and_then(|v| v.as_bool()).unwrap_or(false);
            let only_path = args.get(4).and_then(|v| v.as_str());
            let mut notes_changed = 0usize;
            let mut total_matches = 0usize;
            let mut active_refresh: Option<(String, String)> = None;
            {
                let mut rt = shared.lock();
                let keep_history = rt.settings.keep_history;
                let mut replace_err: Option<String> = None;
                if let Some(v) = rt.vault.as_mut() {
                    let targets: Vec<String> = match only_path {
                        Some(p) => vec![p.to_string()],
                        None => v.all_notes.clone(),
                    };
                    let active = v.active_path().map(|s| s.to_string());
                    let all_paths = v.all_notes.clone();
                    for p in targets {
                        let text = v
                            .documents
                            .get(&p)
                            .map(|d| d.text.clone())
                            .or_else(|| v.index.texts.get(&p).cloned())
                            .or_else(|| fs::read_to_string(v.abs(&p)).ok());
                        let Some(cur) = text else { continue };
                        match vault_search::replace_in_text(&cur, query, replacement, match_case, use_regex) {
                            Ok((updated, count)) if count > 0 => {
                                if write_atomic(&v.abs(&p), &updated).is_ok() {
                                    if keep_history {
                                        v.history.record(&p, &updated);
                                    }
                                    if let Some(doc) = v.documents.get_mut(&p) {
                                        doc.text = updated.clone();
                                        doc.is_dirty = false;
                                        doc.last_saved = Some(now_ms());
                                    }
                                    if active.as_deref() == Some(p.as_str()) {
                                        active_refresh = Some((p.clone(), updated.clone()));
                                    }
                                    v.index.update_note(&p, updated, &all_paths);
                                    notes_changed += 1;
                                    total_matches += count;
                                }
                            }
                            Err(err) => {
                                replace_err = Some(err);
                                break;
                            }
                            _ => {}
                        }
                    }
                    if notes_changed > 0 {
                        v.index_revision += 1;
                        v.show_toast(
                            format!("Replaced {total_matches} match{} in {notes_changed} note{}", if total_matches == 1 { "" } else { "es" }, if notes_changed == 1 { "" } else { "s" }),
                            false,
                        );
                    }
                }
                if let Some(err) = replace_err {
                    rt.error_message = Some(err);
                }
            }
            if let Some((p, t)) = active_refresh {
                emit_editor_call(&app, "setDocument", vec![json!(t), json!(p)]);
            }
            push_state(&app, &shared);
            Ok(json!({ "notes": notes_changed, "matches": total_matches }))
        }
        "linkMentions" => {
            let target_path = args.first().and_then(|v| v.as_str()).unwrap_or("");
            let sources_filter: Option<Vec<String>> = args
                .get(1)
                .and_then(|v| if v.is_null() { None } else { serde_json::from_value(v.clone()).ok() });
            let mut changed = 0usize;
            {
                let mut rt = shared.lock();
                let keep_history = rt.settings.keep_history;
                if let Some(v) = rt.vault.as_mut() {
                    let target_title = paths::stem(target_path).to_string();
                    let aliases = v
                        .index
                        .notes
                        .get(target_path)
                        .map(|i| i.aliases.clone())
                        .unwrap_or_default();
                    let candidates: Vec<String> = sources_filter.unwrap_or_else(|| {
                        v.index
                            .mentions(target_path)
                            .into_iter()
                            .map(|m| m.source)
                            .collect()
                    });
                    let mut seen = std::collections::HashSet::new();
                    let all_paths = v.all_notes.clone();
                    for src in candidates {
                        if src == target_path || !seen.insert(src.clone()) {
                            continue;
                        }
                        let text = v
                            .documents
                            .get(&src)
                            .map(|d| d.text.clone())
                            .or_else(|| v.index.texts.get(&src).cloned())
                            .or_else(|| fs::read_to_string(v.abs(&src)).ok());
                        if let Some(cur) = text {
                            if let Some(updated) = mentions::link_mentions_in_text(&cur, &target_title, &aliases) {
                                if write_atomic(&v.abs(&src), &updated).is_ok() {
                                    if keep_history {
                                        v.history.record(&src, &updated);
                                    }
                                    if let Some(doc) = v.documents.get_mut(&src) {
                                        doc.text = updated.clone();
                                        doc.is_dirty = false;
                                    }
                                    v.index.update_note(&src, updated, &all_paths);
                                    changed += 1;
                                }
                            }
                        }
                    }
                    if changed > 0 {
                        v.index_revision += 1;
                        v.show_toast(format!("Linked mentions in {changed} note{}", if changed == 1 { "" } else { "s" }), false);
                    }
                }
            }
            push_state(&app, &shared);
            Ok(json!(changed))
        }
        "setProperty" => {
            let path = args.first().and_then(|v| v.as_str()).unwrap_or("");
            let key = args.get(1).and_then(|v| v.as_str()).unwrap_or("");
            let val = args.get(2);
            let edit_val = match val {
                None | Some(Value::Null) => None,
                Some(Value::Bool(b)) => Some(PropertyEditValue::Bool(*b)),
                Some(Value::String(s)) => Some(PropertyEditValue::Text(s.clone())),
                Some(Value::Array(arr)) => Some(PropertyEditValue::List(
                    arr.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect(),
                )),
                _ => None,
            };
            let refreshed = {
                let mut rt = shared.lock();
                let keep_history = rt.settings.keep_history;
                rt.vault.as_mut().and_then(|v| {
                    let cur = v
                        .documents
                        .get(path)
                        .map(|d| d.text.clone())
                        .or_else(|| fs::read_to_string(v.abs(path)).ok())?;
                    let updated = properties::set_property_in_text(&cur, key, edit_val.as_ref());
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
            if let Some((p, t)) = refreshed {
                emit_editor_call(&app, "setDocument", vec![json!(t), json!(p)]);
            }
            push_state(&app, &shared);
            Ok(Value::Null)
        }
        "baseRows" => {
            let filters = args.first().and_then(|v| v.as_str()).unwrap_or("");
            let needs: Vec<String> = args
                .get(1)
                .and_then(|v| serde_json::from_value(v.clone()).ok())
                .unwrap_or_default();
            let want_times = needs.iter().any(|n| n == "times");
            let want_backlinks = needs.iter().any(|n| n == "backlinks");
            let want_preview = needs.iter().any(|n| n == "preview");
            let result = {
                let rt = shared.lock();
                if let Some(v) = rt.vault.as_ref() {
                    let matching_paths: Vec<String> = if filters.trim().is_empty() {
                        v.all_notes.clone()
                    } else {
                        let outcome = v.index.search(filters, false, false, 0);
                        if let Some(err) = outcome.error {
                            return Ok(json!({ "rows": [], "error": err }));
                        }
                        outcome.hits.into_iter().map(|h| h.path).collect()
                    };
                    let rows: Vec<Value> = matching_paths
                        .into_iter()
                        .map(|p| {
                            let info = v.index.notes.get(&p);
                            let mut props_map = serde_json::Map::new();
                            if let Some(i) = info {
                                for prop in &i.properties {
                                    let jv = if prop.values.is_empty() {
                                        Value::Null
                                    } else if prop.values.len() == 1 {
                                        json!(prop.values[0])
                                    } else {
                                        json!(prop.values)
                                    };
                                    props_map.insert(prop.key.clone(), jv);
                                }
                            }
                            let (created, modified) = if want_times {
                                file_stat_ms(&v.abs(&p))
                            } else {
                                (None, None)
                            };
                            let backlinks = if want_backlinks {
                                v.index.backlinks(&p).len()
                            } else {
                                0
                            };
                            let preview = if want_preview {
                                v.index
                                    .texts
                                    .get(&p)
                                    .map(|t| t.lines().take(5).collect::<Vec<_>>().join(" "))
                                    .unwrap_or_default()
                            } else {
                                String::new()
                            };
                            json!({
                                "path": p,
                                "title": paths::stem(&p),
                                "folder": paths::dirname(&p),
                                "tags": info.map(|i| i.tags.clone()).unwrap_or_default(),
                                "properties": props_map,
                                "created": created,
                                "modified": modified,
                                "backlinks": backlinks,
                                "preview": preview,
                            })
                        })
                        .collect();
                    json!({ "rows": rows, "error": Value::Null })
                } else {
                    json!({ "rows": [], "error": Value::Null })
                }
            };
            Ok(result)
        }
        "createBase" => {
            let folder = args.first().and_then(|v| v.as_str()).unwrap_or("");
            let created = {
                let mut rt = shared.lock();
                let with_times = matches!(rt.settings.file_sort.as_str(), "modified" | "created");
                rt.vault.as_mut().and_then(|v| {
                    let mut n = 0usize;
                    let rel = loop {
                        let base_name = if n == 0 {
                            "Untitled.base".to_string()
                        } else {
                            format!("Untitled {n}.base")
                        };
                        let cand = if folder.is_empty() {
                            base_name
                        } else {
                            format!("{}/{base_name}", folder.trim_end_matches('/'))
                        };
                        if !v.abs(&cand).exists() {
                            break cand;
                        }
                        n += 1;
                    };
                    let default_yaml = "views:\n  - type: table\n    name: Table\n";
                    write_atomic(&v.abs(&rel), default_yaml).ok()?;
                    let scan = scan_vault(&v.root, with_times);
                    v.tree = scan.tree;
                    v.all_notes = scan.notes;
                    v.bases = scan.bases;
                    v.tree_revision += 1;
                    Some(rel)
                })
            };
            if let Some(rel) = created {
                push_tree(&app, &shared);
                open_note(&app, &shared, &rel, false);
            }
            Ok(Value::Null)
        }
        "extractSelection" => {
            let src_path = args.first().and_then(|v| v.as_str()).unwrap_or("");
            let selected = args.get(3).and_then(|v| v.as_str()).unwrap_or("");
            let target_name = args.get(4).and_then(|v| v.as_str()).unwrap_or("Extracted");
            let embed = args.get(5).and_then(|v| v.as_bool()).unwrap_or(false);
            if let Some(new_rel) = create_named_note(&shared, target_name) {
                let refreshed = {
                    let mut rt = shared.lock();
                    let keep_history = rt.settings.keep_history;
                    rt.vault.as_mut().and_then(|v| {
                        write_atomic(&v.abs(&new_rel), selected).ok()?;
                        let all = v.all_notes.clone();
                        v.index.update_note(&new_rel, selected.to_string(), &all);
                        let src_text = v
                            .documents
                            .get(src_path)
                            .map(|d| d.text.clone())
                            .or_else(|| fs::read_to_string(v.abs(src_path)).ok())?;
                        let link = if embed {
                            format!("![[{}]]", paths::stem(&new_rel))
                        } else {
                            format!("[[{}]]", paths::stem(&new_rel))
                        };
                        let updated_src = src_text.replacen(selected, &link, 1);
                        write_atomic(&v.abs(src_path), &updated_src).ok()?;
                        if keep_history {
                            v.history.record(src_path, &updated_src);
                        }
                        if let Some(doc) = v.documents.get_mut(src_path) {
                            doc.text = updated_src.clone();
                            doc.is_dirty = false;
                        }
                        v.index.update_note(src_path, updated_src.clone(), &all);
                        v.index_revision += 1;
                        Some(updated_src)
                    })
                };
                if let Some(t) = refreshed {
                    emit_editor_call(&app, "setDocument", vec![json!(t), json!(src_path)]);
                }
                push_tree(&app, &shared);
                push_state(&app, &shared);
            }
            Ok(Value::Null)
        }
        "mergeNote" => {
            let source = args.first().and_then(|v| v.as_str()).unwrap_or("");
            let target = args.get(1).and_then(|v| v.as_str()).unwrap_or("");
            let with_heading = args.get(2).and_then(|v| v.as_bool()).unwrap_or(true);
            if !source.is_empty() && !target.is_empty() && source != target {
                {
                    let mut rt = shared.lock();
                    let keep_history = rt.settings.keep_history;
                    let with_times = matches!(rt.settings.file_sort.as_str(), "modified" | "created");
                    if let Some(v) = rt.vault.as_mut() {
                        if let (Ok(src_t), Ok(tgt_t)) = (
                            fs::read_to_string(v.abs(source)),
                            fs::read_to_string(v.abs(target)),
                        ) {
                            let sep = if with_heading {
                                format!("\n\n## {}\n\n", paths::stem(source))
                            } else {
                                "\n\n".to_string()
                            };
                            let combined = format!("{}{sep}{src_t}", tgt_t.trim_end());
                            if write_atomic(&v.abs(target), &combined).is_ok() {
                                if keep_history {
                                    v.history.record(target, &combined);
                                }
                                let _ = trash::delete(v.abs(source));
                                v.documents.remove(source);
                                v.tabs.retain(|t| t.path.as_deref() != Some(source));
                                let scan = scan_vault(&v.root, with_times);
                                v.tree = scan.tree;
                                v.all_notes = scan.notes;
                                v.tree_revision += 1;
                                let all = v.all_notes.clone();
                                v.index.remove_note(source, &all);
                                v.index.update_note(target, combined, &all);
                                v.rewrite_vault_links(source, target, keep_history);
                                v.index_revision += 1;
                            }
                        }
                    }
                }
                push_tree(&app, &shared);
                open_note(&app, &shared, target, false);
            }
            Ok(Value::Null)
        }
        "fetchPageTitle" => {
            let enabled = shared.lock().settings.fetch_link_titles;
            if !enabled {
                return Ok(Value::Null);
            }
            let url = args.first().and_then(|v| v.as_str()).unwrap_or("").to_string();
            let title = tauri::async_runtime::spawn_blocking(move || page_title::fetch_page_title(&url))
                .await
                .ok()
                .flatten();
            Ok(serde_json::to_value(title).unwrap())
        }
        "addStarterGuide" => {
            let opened = {
                let mut rt = shared.lock();
                let with_times = matches!(rt.settings.file_sort.as_str(), "modified" | "created");
                rt.vault.as_mut().and_then(|v| {
                    let target = v.abs("Start Here.md");
                    if !target.exists() {
                        let guide = "# Welcome to Holocron\n\nHolocron stores every note as a plain `.md` file in your folder — no database, no lock-in.\n\n- Press **Ctrl+O** for Quick Open\n- Press **Ctrl+Shift+F** for full-text search\n- Try linking to [[Linked Note]]\n";
                        let _ = write_atomic(&target, guide);
                        let linked = v.abs("Linked Note.md");
                        if !linked.exists() {
                            let _ = write_atomic(&linked, "# Linked Note\n\nLinked from [[Start Here]].\n");
                        }
                        let scan = scan_vault(&v.root, with_times);
                        v.tree = scan.tree;
                        v.all_notes = scan.notes;
                        v.tree_revision += 1;
                    }
                    Some("Start Here.md".to_string())
                })
            };
            if let Some(rel) = opened {
                push_tree(&app, &shared);
                open_note(&app, &shared, &rel, true);
            }
            Ok(Value::Null)
        }

        // ---- Split Panes (UI-40, UI-47), Stacked Tabs (UI-48), Workspaces (UI-49) ----
        "openInSplit" | "openLinkInSplit" => {
            let raw = args.first().and_then(|v| v.as_str()).unwrap_or("");
            let dir = if args.get(1).and_then(|v| v.as_str()) == Some("column") { "column" } else { "row" };
            let resolved_path = if name == "openLinkInSplit" {
                shared.lock().vault.as_ref().and_then(|v| v.index.resolve_link(raw))
            } else {
                Some(raw.to_string())
            };
            if let Some(path) = resolved_path {
                split_and_show(&app, &shared, MAIN_PANE, dir, Some(path), false, None, None);
            }
            Ok(Value::Null)
        }
        "splitActiveNote" => {
            let dir = if args.first().and_then(|v| v.as_str()) == Some("column") { "column" } else { "row" };
            let active = shared.lock().vault.as_ref().and_then(|v| v.active_path().map(|s| s.to_string()));
            split_and_show(&app, &shared, MAIN_PANE, dir, active, false, None, None);
            Ok(Value::Null)
        }
        "openReadingViewBeside" => {
            let active = shared.lock().vault.as_ref().and_then(|v| v.active_path().map(|s| s.to_string()));
            split_and_show(&app, &shared, MAIN_PANE, "row", active, false, Some(true), Some("reading".into()));
            Ok(Value::Null)
        }
        "splitPane" => {
            let target = args.first().and_then(|v| v.as_str()).unwrap_or(MAIN_PANE);
            let dir = if args.get(1).and_then(|v| v.as_str()) == Some("column") { "column" } else { "row" };
            let path = args.get(2).and_then(|v| v.as_str()).map(|s| s.to_string());
            let before = args.get(3).and_then(|v| v.as_bool()).unwrap_or(false);
            split_and_show(&app, &shared, target, dir, path, before, None, None);
            Ok(Value::Null)
        }
        "showInPane" => {
            if let (Some(id), Some(path)) = (
                args.first().and_then(|v| v.as_str()),
                args.get(1).and_then(|v| v.as_str()),
            ) {
                if id == MAIN_PANE {
                    open_note(&app, &shared, path, false);
                } else {
                    let doc_text = {
                        let mut rt = shared.lock();
                        if let Some(v) = rt.vault.as_mut() {
                            v.layout.set_pane_path(id, Some(path.to_string()));
                            let key = format!("layout:{}", v.root.to_string_lossy());
                            let layout = v.layout.clone();
                            let text = ensure_doc_loaded(v, path);
                            rt.store.set(key, &layout);
                            text
                        } else {
                            None
                        }
                    };
                    if let Some(text) = doc_text {
                        emit_editor_call_pane(&app, Some(id.to_string()), "setDocument", vec![json!(text), json!(path)]);
                    }
                    push_state(&app, &shared);
                }
            }
            Ok(Value::Null)
        }
        "closePane" => {
            let id = args.first().and_then(|v| v.as_str()).map(|s| s.to_string());
            {
                let mut rt = shared.lock();
                if let Some(v) = rt.vault.as_mut() {
                    let target = id.unwrap_or_else(|| v.layout.focused.clone());
                    if v.layout.remove_pane(&target) {
                        let key = format!("layout:{}", v.root.to_string_lossy());
                        let layout = v.layout.clone();
                        rt.store.set(key, &layout);
                    }
                }
            }
            push_state(&app, &shared);
            Ok(Value::Null)
        }
        "closeSplit" => {
            {
                let mut rt = shared.lock();
                if let Some(v) = rt.vault.as_mut() {
                    v.layout = Layout::single_pane();
                    let key = format!("layout:{}", v.root.to_string_lossy());
                    let layout = v.layout.clone();
                    rt.store.set(key, &layout);
                }
            }
            push_state(&app, &shared);
            Ok(Value::Null)
        }
        "splitToTab" => {
            let id = args.first().and_then(|v| v.as_str()).map(|s| s.to_string());
            let path = {
                let mut rt = shared.lock();
                let mut layout_save: Option<(String, Layout)> = None;
                let found = rt.vault.as_mut().and_then(|v| {
                    let target = id.unwrap_or_else(|| v.layout.focused.clone());
                    let found = v
                        .layout
                        .leaves()
                        .into_iter()
                        .find(|(pid, _, _, _)| pid == &target)
                        .and_then(|(_, p, _, _)| p);
                    if v.layout.remove_pane(&target) {
                        layout_save = Some((format!("layout:{}", v.root.to_string_lossy()), v.layout.clone()));
                    }
                    found
                });
                if let Some((key, layout)) = layout_save {
                    rt.store.set(key, &layout);
                }
                found
            };
            if let Some(p) = path {
                open_note(&app, &shared, &p, true);
            } else {
                push_state(&app, &shared);
            }
            Ok(Value::Null)
        }
        "focusPane" => {
            if let Some(id) = args.first().and_then(|v| v.as_str()) {
                if let Some(v) = shared.lock().vault.as_mut() {
                    if v.layout.has_pane(id) {
                        v.layout.focused = id.to_string();
                    }
                }
                push_state(&app, &shared);
            }
            Ok(Value::Null)
        }
        "focusNextPane" => {
            let delta = args.first().and_then(|v| v.as_i64()).unwrap_or(1);
            if let Some(v) = shared.lock().vault.as_mut() {
                let leaves = v.layout.leaves();
                if leaves.len() > 1 {
                    let cur = leaves.iter().position(|(id, _, _, _)| id == &v.layout.focused).unwrap_or(0);
                    let next = ((cur as isize + if delta < 0 { -1 } else { 1 }).rem_euclid(leaves.len() as isize)) as usize;
                    v.layout.focused = leaves[next].0.clone();
                }
            }
            push_state(&app, &shared);
            Ok(Value::Null)
        }
        "setPaneRatios" => {
            if let (Some(split_id), Some(ratios)) = (
                args.first().and_then(|v| v.as_str()),
                args.get(1).and_then(|v| serde_json::from_value::<Vec<f64>>(v.clone()).ok()),
            ) {
                let mut rt = shared.lock();
                if let Some(v) = rt.vault.as_mut() {
                    if v.layout.set_ratios(split_id, ratios) {
                        let key = format!("layout:{}", v.root.to_string_lossy());
                        let layout = v.layout.clone();
                        rt.store.set(key, &layout);
                    }
                }
            }
            push_state(&app, &shared);
            Ok(Value::Null)
        }
        "setPaneLinked" => {
            if let (Some(id), Some(linked)) = (
                args.first().and_then(|v| v.as_str()),
                args.get(1).and_then(|v| v.as_bool()),
            ) {
                let mut rt = shared.lock();
                if let Some(v) = rt.vault.as_mut() {
                    v.layout.set_pane_linked(id, linked);
                    let key = format!("layout:{}", v.root.to_string_lossy());
                    let layout = v.layout.clone();
                    rt.store.set(key, &layout);
                }
            }
            push_state(&app, &shared);
            Ok(Value::Null)
        }
        "setPaneMode" => {
            if let Some(id) = args.first().and_then(|v| v.as_str()) {
                let mode = args.get(1).and_then(|v| v.as_str()).map(|s| s.to_string());
                let mut rt = shared.lock();
                if let Some(v) = rt.vault.as_mut() {
                    v.layout.set_pane_mode(id, mode);
                    let key = format!("layout:{}", v.root.to_string_lossy());
                    let layout = v.layout.clone();
                    rt.store.set(key, &layout);
                }
            }
            push_state(&app, &shared);
            Ok(Value::Null)
        }
        "setStackTabs" => {
            let on = args.first().and_then(|v| v.as_bool()).unwrap_or(false);
            {
                let mut rt = shared.lock();
                if let Some(v) = rt.vault.as_mut() {
                    v.stack_tabs = on;
                    let key = format!("stackTabs:{}", v.root.to_string_lossy());
                    rt.store.set(key, &on);
                }
            }
            push_state(&app, &shared);
            Ok(Value::Null)
        }
        "saveWorkspace" => {
            if let Some(ws_name) = args.first().and_then(|v| v.as_str()) {
                let ui = args.get(1).cloned().filter(|v| !v.is_null());
                let clean = ws_name.trim();
                if !clean.is_empty() {
                    let mut rt = shared.lock();
                    if let Some(v) = rt.vault.as_mut() {
                        let tab_paths: Vec<String> = v.tabs.iter().filter_map(|t| t.path.clone()).collect();
                        let pinned = v.tabs.iter().filter(|t| t.pinned && t.path.is_some()).count();
                        let active = v
                            .active_tab_id
                            .as_deref()
                            .and_then(|id| v.tabs.iter().filter(|t| t.path.is_some()).position(|t| t.id == id))
                            .unwrap_or(0);
                        let ws = Workspace {
                            layout: v.layout.clone(),
                            tabs: tab_paths,
                            pinned,
                            active,
                            ui,
                        };
                        v.workspaces.insert(clean.to_string(), ws);
                        v.last_workspace = Some(clean.to_string());
                        let root_key = v.root.to_string_lossy().to_string();
                        let all_ws = v.workspaces.clone();
                        v.show_toast(format!("Saved workspace “{clean}”"), false);
                        rt.store.set(format!("workspaces:{root_key}"), &all_ws);
                        rt.store.set(format!("lastWorkspace:{root_key}"), &clean.to_string());
                    }
                }
                push_state(&app, &shared);
            }
            Ok(Value::Null)
        }
        "loadWorkspace" | "loadLastWorkspace" => {
            let requested = args.first().and_then(|v| v.as_str()).map(|s| s.to_string());
            let (ui_out, active_payload) = {
                let mut rt = shared.lock();
                if let Some(v) = rt.vault.as_mut() {
                    let ws_name = requested.or_else(|| v.last_workspace.clone());
                    if let Some(name_str) = ws_name {
                        if let Some(ws) = v.workspaces.get(&name_str).cloned() {
                            v.layout = ws.layout.clone();
                            v.tabs = ws
                                .tabs
                                .iter()
                                .enumerate()
                                .map(|(i, p)| Tab {
                                    id: uuid::Uuid::new_v4().to_string(),
                                    path: Some(p.clone()),
                                    pinned: i < ws.pinned,
                                    back: Vec::new(),
                                    forward: Vec::new(),
                                })
                                .collect();
                            v.active_tab_id = v.tabs.get(ws.active).or_else(|| v.tabs.first()).map(|t| t.id.clone());
                            v.last_workspace = Some(name_str.clone());
                            let root_key = v.root.to_string_lossy().to_string();
                            let layout = v.layout.clone();
                            let payload = active_note_payload(v);
                            v.show_toast(format!("Loaded workspace “{name_str}”"), false);
                            rt.store.set(format!("layout:{root_key}"), &layout);
                            rt.store.set(format!("lastWorkspace:{root_key}"), &name_str);
                            (ws.ui, payload)
                        } else {
                            (None, None)
                        }
                    } else {
                        (None, None)
                    }
                } else {
                    (None, None)
                }
            };
            sync_editor_to_payload(&app, active_payload);
            push_state(&app, &shared);
            Ok(ui_out.unwrap_or(Value::Null))
        }
        "deleteWorkspace" => {
            if let Some(ws_name) = args.first().and_then(|v| v.as_str()) {
                let mut rt = shared.lock();
                if let Some(v) = rt.vault.as_mut() {
                    if v.workspaces.remove(ws_name).is_some() {
                        if v.last_workspace.as_deref() == Some(ws_name) {
                            v.last_workspace = None;
                        }
                        let root_key = v.root.to_string_lossy().to_string();
                        let all_ws = v.workspaces.clone();
                        rt.store.set(format!("workspaces:{root_key}"), &all_ws);
                    }
                }
                push_state(&app, &shared);
            }
            Ok(Value::Null)
        }

        // ---- External Conflict & Sync Conflict Resolution (UI-41) ----
        "resolveConflict" => {
            let choice = args.first().and_then(|v| v.as_str()).unwrap_or("mine");
            let refreshed = {
                let mut rt = shared.lock();
                let keep_history = rt.settings.keep_history;
                rt.vault.as_mut().and_then(|v| {
                    let path = v.active_path()?.to_string();
                    let doc = v.documents.get_mut(&path)?;
                    let conflict = doc.conflict.take()?;
                    let final_text = match choice {
                        "disk" => conflict.disk_text,
                        "merge" => conflict.merged_text.unwrap_or_else(|| doc.text.clone()),
                        "both" => format!("{}\n\n---\n\n{}", doc.text.trim_end(), conflict.disk_text),
                        _ => doc.text.clone(),
                    };
                    let abs = v.root.join(path.replace('/', std::path::MAIN_SEPARATOR_STR));
                    let _ = write_atomic(&abs, &final_text);
                    if keep_history {
                        v.history.record(&path, &final_text);
                    }
                    doc.text = final_text.clone();
                    doc.disk_base = final_text.clone();
                    doc.is_dirty = false;
                    doc.last_saved = Some(now_ms());
                    let all = v.all_notes.clone();
                    v.index.update_note(&path, final_text.clone(), &all);
                    v.index_revision += 1;
                    Some((path, final_text))
                })
            };
            if let Some((p, t)) = refreshed {
                emit_editor_call(&app, "setDocument", vec![json!(t), json!(p)]);
            }
            push_state(&app, &shared);
            Ok(Value::Null)
        }
        "restoreMissing" => {
            if let Some(path) = args.first().and_then(|v| v.as_str()) {
                let mut rt = shared.lock();
                let with_times = matches!(rt.settings.file_sort.as_str(), "modified" | "created");
                if let Some(v) = rt.vault.as_mut() {
                    if let Some(doc) = v.documents.get_mut(path) {
                        let abs = v.root.join(path.replace('/', std::path::MAIN_SEPARATOR_STR));
                        if write_atomic(&abs, &doc.text).is_ok() {
                            doc.disk_base = doc.text.clone();
                            doc.is_dirty = false;
                            doc.last_saved = Some(now_ms());
                            let scan = scan_vault(&v.root, with_times);
                            v.tree = scan.tree;
                            v.all_notes = scan.notes;
                            v.tree_revision += 1;
                        }
                    }
                }
                push_tree(&app, &shared);
                push_state(&app, &shared);
            }
            Ok(Value::Null)
        }
        "discardMissing" => {
            if let Some(path) = args.first().and_then(|v| v.as_str()) {
                let next_doc = {
                    let mut rt = shared.lock();
                    rt.vault.as_mut().and_then(|v| {
                        v.documents.remove(path);
                        v.tabs.retain(|t| t.path.as_deref() != Some(path));
                        if !v.tabs.iter().any(|t| Some(t.id.as_str()) == v.active_tab_id.as_deref()) {
                            v.active_tab_id = v.tabs.first().map(|t| t.id.clone());
                        }
                        active_note_payload(v)
                    })
                };
                sync_editor_to_payload(&app, next_doc);
                push_state(&app, &shared);
            }
            Ok(Value::Null)
        }
        "syncConflictTexts" => {
            let copy = args.first().and_then(|v| v.as_str()).unwrap_or("");
            let res = {
                let rt = shared.lock();
                rt.vault.as_ref().and_then(|v| {
                    let list = sync_conflicts::find_sync_conflicts(&v.all_notes, v.hostname.as_deref());
                    let sc = list.into_iter().find(|c| c.copy == copy)?;
                    let orig_text = fs::read_to_string(v.abs(&sc.original)).ok()?;
                    let copy_text = fs::read_to_string(v.abs(&sc.copy)).ok()?;
                    Some(json!({ "original": orig_text, "copy": copy_text }))
                })
            };
            Ok(res.unwrap_or(Value::Null))
        }
        "resolveSyncConflict" => {
            let copy = args.first().and_then(|v| v.as_str()).unwrap_or("");
            let choice = args.get(1).and_then(|v| v.as_str()).unwrap_or("original");
            {
                let mut rt = shared.lock();
                let keep_history = rt.settings.keep_history;
                let with_times = matches!(rt.settings.file_sort.as_str(), "modified" | "created");
                if let Some(v) = rt.vault.as_mut() {
                    let list = sync_conflicts::find_sync_conflicts(&v.all_notes, v.hostname.as_deref());
                    if let Some(sc) = list.into_iter().find(|c| c.copy == copy) {
                        if choice == "keepBoth" {
                            v.ignored_conflicts.push(sc.copy.clone());
                            let key = format!("ignoredConflicts:{}", v.root.to_string_lossy());
                            let list_ig = v.ignored_conflicts.clone();
                            rt.store.set(key, &list_ig);
                        } else {
                            if choice == "copy" || choice == "combine" {
                                if let (Ok(orig_t), Ok(copy_t)) = (
                                    fs::read_to_string(v.abs(&sc.original)),
                                    fs::read_to_string(v.abs(&sc.copy)),
                                ) {
                                    let final_t = if choice == "copy" {
                                        copy_t
                                    } else {
                                        format!("{}\n\n---\n\n{}", orig_t.trim_end(), copy_t)
                                    };
                                    if write_atomic(&v.abs(&sc.original), &final_t).is_ok() {
                                        if keep_history {
                                            v.history.record(&sc.original, &final_t);
                                        }
                                        if let Some(doc) = v.documents.get_mut(&sc.original) {
                                            doc.text = final_t.clone();
                                            doc.disk_base = final_t.clone();
                                            doc.is_dirty = false;
                                        }
                                        let all = v.all_notes.clone();
                                        v.index.update_note(&sc.original, final_t, &all);
                                    }
                                }
                            }
                            let _ = trash::delete(v.abs(&sc.copy));
                            v.documents.remove(&sc.copy);
                            v.tabs.retain(|t| t.path.as_deref() != Some(sc.copy.as_str()));
                            let scan = scan_vault(&v.root, with_times);
                            v.tree = scan.tree;
                            v.all_notes = scan.notes;
                            v.tree_revision += 1;
                            let all = v.all_notes.clone();
                            v.index.remove_note(&sc.copy, &all);
                            v.index_revision += 1;
                        }
                    }
                }
            }
            push_tree(&app, &shared);
            push_state(&app, &shared);
            Ok(Value::Null)
        }

        "createNoteForBase" => {
            let base_rel = args.first().and_then(|v| v.as_str()).unwrap_or("");
            let folder = paths::dirname(base_rel);
            if let Some(rel) = create_untitled_note(&shared, folder, "") {
                push_tree(&app, &shared);
                open_note(&app, &shared, &rel, false);
                emit_editor_call(&app, "focus", vec![]);
            }
            Ok(Value::Null)
        }
        "splitAtHeading" => {
            let path = args.first().and_then(|v| v.as_str()).unwrap_or("");
            let line = args.get(1).and_then(|v| v.as_u64()).unwrap_or(1) as usize;
            let split_result = {
                let rt = shared.lock();
                rt.vault.as_ref().and_then(|v| {
                    let cur = v
                        .documents
                        .get(path)
                        .map(|d| d.text.clone())
                        .or_else(|| fs::read_to_string(v.abs(path)).ok())?;
                    heading_links::split_at_heading(&cur, line)
                })
            };
            if let Some((title, remaining, extracted)) = split_result {
                let folder = paths::dirname(path);
                let target_name = if folder.is_empty() {
                    title.clone()
                } else {
                    format!("{folder}/{title}")
                };
                if let Some(new_rel) = create_named_note(&shared, &target_name) {
                    {
                        let mut rt = shared.lock();
                        let keep_history = rt.settings.keep_history;
                        if let Some(v) = rt.vault.as_mut() {
                            let _ = write_atomic(&v.abs(&new_rel), &extracted);
                            let _ = write_atomic(&v.abs(path), &remaining);
                            if keep_history {
                                v.history.record(path, &remaining);
                            }
                            if let Some(doc) = v.documents.get_mut(path) {
                                doc.text = remaining.clone();
                                doc.disk_base = remaining.clone();
                                doc.is_dirty = false;
                            }
                            let all = v.all_notes.clone();
                            v.index.update_note(&new_rel, extracted, &all);
                            v.index.update_note(path, remaining.clone(), &all);
                            v.index_revision += 1;
                            v.show_toast(format!("Split “{title}” into new note"), false);
                        }
                    }
                    emit_editor_call(&app, "setDocument", vec![json!(remaining), json!(path)]);
                    push_tree(&app, &shared);
                    push_state(&app, &shared);
                }
            }
            Ok(Value::Null)
        }

        // ---- Attachment Hygiene: Cleanup, Organise, Empty Unused, Undo ----
        "requestAttachmentCleanup" => {
            {
                let mut rt = shared.lock();
                if let Some(v) = rt.vault.as_mut() {
                    let report = attachment_usage::analyze_usage(&v.attachments, &v.index.texts);
                    let mut items: Vec<AttachmentCleanupItem> = v
                        .attachments
                        .iter()
                        .filter(|att| !report.used_by.contains_key(*att))
                        .map(|att| {
                            let size = fs::metadata(v.abs(att)).map(|m| m.len()).unwrap_or(0);
                            AttachmentCleanupItem {
                                path: att.clone(),
                                size,
                                is_image: paths::is_image(att),
                                mentioned_in: report.mentioned_by.get(att).cloned().unwrap_or_default(),
                            }
                        })
                        .collect();
                    items.sort_by(|a, b| paths::natural_cmp(&a.path, &b.path));
                    v.attachment_cleanup = Some(items);
                }
            }
            push_state(&app, &shared);
            Ok(Value::Null)
        }
        "cancelAttachmentCleanup" => {
            if let Some(v) = shared.lock().vault.as_mut() {
                v.attachment_cleanup = None;
            }
            push_state(&app, &shared);
            Ok(Value::Null)
        }
        "confirmAttachmentCleanup" => {
            let chosen: Vec<String> = args
                .first()
                .and_then(|v| serde_json::from_value(v.clone()).ok())
                .unwrap_or_default();
            {
                let mut rt = shared.lock();
                let with_times = matches!(rt.settings.file_sort.as_str(), "modified" | "created");
                if let Some(v) = rt.vault.as_mut() {
                    v.attachment_cleanup = None;
                    let mut moves = Vec::new();
                    for rel in &chosen {
                        let dest = format!("{UNUSED_FOLDER}/{rel}");
                        let from_abs = v.abs(rel);
                        let to_abs = v.abs(&dest);
                        if from_abs.exists() {
                            if let Some(parent) = to_abs.parent() {
                                let _ = fs::create_dir_all(parent);
                            }
                            if fs::rename(&from_abs, &to_abs).is_ok() {
                                moves.push(AttachmentMove {
                                    from: rel.clone(),
                                    to: dest,
                                });
                            }
                        }
                    }
                    if !moves.is_empty() {
                        let summary = format!(
                            "Moved {} unused attachment{} to {UNUSED_FOLDER}",
                            moves.len(),
                            if moves.len() == 1 { "" } else { "s" }
                        );
                        append_attachment_log(&v.root, "cleanup", &summary, moves);
                        let scan = scan_vault(&v.root, with_times);
                        v.attachments = scan.attachments;
                        v.tree_revision += 1;
                        v.show_toast(summary, false);
                    }
                }
            }
            push_state(&app, &shared);
            Ok(Value::Null)
        }
        "requestAttachmentOrganise" => {
            let scope = args.first().and_then(|v| v.as_str()).map(|s| s.to_string());
            {
                let mut rt = shared.lock();
                let att_folder = rt.settings.attachment_folder.clone();
                let per_note = rt.settings.attachment_layout == "perNote";
                if let Some(v) = rt.vault.as_mut() {
                    let report = attachment_usage::analyze_usage(&v.attachments, &v.index.texts);
                    let plan = attachment_usage::plan_organise(
                        &v.attachments,
                        &report,
                        &att_folder,
                        per_note,
                        scope.as_deref(),
                    );
                    v.attachment_organise = Some(plan);
                }
            }
            push_state(&app, &shared);
            Ok(Value::Null)
        }
        "cancelAttachmentOrganise" => {
            if let Some(v) = shared.lock().vault.as_mut() {
                v.attachment_organise = None;
            }
            push_state(&app, &shared);
            Ok(Value::Null)
        }
        "confirmAttachmentOrganise" => {
            let filter_sources: Option<Vec<String>> = args
                .first()
                .and_then(|v| if v.is_null() { None } else { serde_json::from_value(v.clone()).ok() });
            {
                let mut rt = shared.lock();
                let with_times = matches!(rt.settings.file_sort.as_str(), "modified" | "created");
                let keep_history = rt.settings.keep_history;
                if let Some(v) = rt.vault.as_mut() {
                    if let Some(plan) = v.attachment_organise.take() {
                        let mut done_moves = Vec::new();
                        for mv in plan.moves {
                            if let Some(ref allow) = filter_sources {
                                if !allow.iter().any(|s| s == &mv.from) {
                                    continue;
                                }
                            }
                            let from_abs = v.abs(&mv.from);
                            let to_abs = v.abs(&mv.to);
                            if from_abs.exists() && !to_abs.exists() {
                                if let Some(parent) = to_abs.parent() {
                                    let _ = fs::create_dir_all(parent);
                                }
                                if fs::rename(&from_abs, &to_abs).is_ok() {
                                    v.rewrite_vault_links(&mv.from, &mv.to, keep_history);
                                    done_moves.push(mv);
                                }
                            }
                        }
                        if !done_moves.is_empty() {
                            let summary = format!(
                                "Organised {} attachment{}",
                                done_moves.len(),
                                if done_moves.len() == 1 { "" } else { "s" }
                            );
                            append_attachment_log(&v.root, "organise", &summary, done_moves);
                            let scan = scan_vault(&v.root, with_times);
                            v.attachments = scan.attachments;
                            v.tree_revision += 1;
                            v.show_toast(summary, false);
                        }
                    }
                }
            }
            emit_editor_call(&app, "refreshImages", vec![]);
            push_state(&app, &shared);
            Ok(Value::Null)
        }
        "requestEmptyUnused" => {
            {
                let mut rt = shared.lock();
                if let Some(v) = rt.vault.as_mut() {
                    let dir = v.abs(UNUSED_FOLDER);
                    let count = count_files_recursive(&dir);
                    if count == 0 {
                        v.show_toast("No unused attachments to empty.", false);
                    } else {
                        v.attachment_confirm = Some(AttachmentConfirmView {
                            title: "Empty Unused Attachments?".into(),
                            message: format!(
                                "Move {count} file{} in {UNUSED_FOLDER} to the Recycle Bin?",
                                if count == 1 { "" } else { "s" }
                            ),
                            confirm_label: "Empty Unused".into(),
                            danger: true,
                        });
                        v.pending_attachment_op = Some(PendingAttachmentOp::EmptyUnused);
                    }
                }
            }
            push_state(&app, &shared);
            Ok(Value::Null)
        }
        "requestAttachmentUndo" => {
            {
                let mut rt = shared.lock();
                if let Some(v) = rt.vault.as_mut() {
                    let entries = read_attachment_log(&v.root);
                    if let Some(last) = entries.into_iter().rev().find(|e| !e.undone) {
                        v.attachment_confirm = Some(AttachmentConfirmView {
                            title: "Undo Last Attachment Change?".into(),
                            message: format!("Undo “{}”?", last.summary),
                            confirm_label: "Undo".into(),
                            danger: false,
                        });
                        v.pending_attachment_op = Some(PendingAttachmentOp::UndoLast);
                    } else {
                        v.show_toast("Nothing to undo.", false);
                    }
                }
            }
            push_state(&app, &shared);
            Ok(Value::Null)
        }
        "cancelAttachmentAction" => {
            if let Some(v) = shared.lock().vault.as_mut() {
                v.attachment_confirm = None;
                v.pending_attachment_op = None;
            }
            push_state(&app, &shared);
            Ok(Value::Null)
        }
        "confirmAttachmentAction" => {
            {
                let mut rt = shared.lock();
                let with_times = matches!(rt.settings.file_sort.as_str(), "modified" | "created");
                let keep_history = rt.settings.keep_history;
                if let Some(v) = rt.vault.as_mut() {
                    v.attachment_confirm = None;
                    if let Some(op) = v.pending_attachment_op.take() {
                        match op {
                            PendingAttachmentOp::EmptyUnused => {
                                let dir = v.abs(UNUSED_FOLDER);
                                if dir.exists() && trash::delete(&dir).is_ok() {
                                    v.show_toast("Moved unused attachments to Recycle Bin", false);
                                }
                            }
                            PendingAttachmentOp::UndoLast => {
                                let mut entries = read_attachment_log(&v.root);
                                if let Some(last) = entries.iter_mut().rev().find(|e| !e.undone) {
                                    let mut restored = 0usize;
                                    for mv in last.moves.iter().rev() {
                                        let from_abs = v.abs(&mv.to);
                                        let to_abs = v.abs(&mv.from);
                                        if from_abs.exists() && !to_abs.exists() {
                                            if let Some(parent) = to_abs.parent() {
                                                let _ = fs::create_dir_all(parent);
                                            }
                                            if fs::rename(&from_abs, &to_abs).is_ok() {
                                                v.rewrite_vault_links(&mv.to, &mv.from, keep_history);
                                                restored += 1;
                                            }
                                        }
                                    }
                                    last.undone = true;
                                    write_attachment_log(&v.root, &entries);
                                    let scan = scan_vault(&v.root, with_times);
                                    v.attachments = scan.attachments;
                                    v.tree_revision += 1;
                                    v.show_toast(
                                        format!("Restored {restored} attachment{}", if restored == 1 { "" } else { "s" }),
                                        false,
                                    );
                                }
                            }
                        }
                    }
                }
            }
            emit_editor_call(&app, "refreshImages", vec![]);
            push_state(&app, &shared);
            Ok(Value::Null)
        }

        // ---- Misc no-op / stubbed commands ----
        "reload" | "cursor" => {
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

    let pane = message
        .get("pane")
        .and_then(|v| v.as_str())
        .filter(|p| !p.is_empty() && *p != MAIN_PANE)
        .map(|s| s.to_string());

    match msg_type {
        "ready" => {
            if let Some(pane_id) = pane {
                let doc_to_load = {
                    let mut rt = shared.lock();
                    rt.vault.as_mut().and_then(|v| {
                        let target_path = if let Some(tab_id) = pane_id.strip_prefix("tab:") {
                            v.tabs.iter().find(|t| t.id == tab_id).and_then(|t| t.path.clone())
                        } else {
                            v.layout.leaves().into_iter().find(|(id, _, _, _)| id == &pane_id).and_then(|(_, p, _, _)| p)
                        }?;
                        let text = ensure_doc_loaded(v, &target_path)?;
                        Some((target_path, text, v.completion_data()))
                    })
                };
                if let Some((path, text, data)) = doc_to_load {
                    emit_editor_call_pane(&app, Some(pane_id.clone()), "setDocument", vec![json!(text), json!(path)]);
                    emit_editor_call_pane(&app, Some(pane_id), "setVaultData", vec![data]);
                }
                return Ok(());
            }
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
            let raw_id = message.get("id").and_then(|v| v.as_str()).unwrap_or("");
            let text = message.get("text").and_then(|v| v.as_str()).unwrap_or("");
            let mut auto_renamed: Option<(String, String)> = None;
            if !raw_id.is_empty() {
                let mut rt = shared.lock();
                let keep_history = rt.settings.keep_history;
                let auto_title_on = rt.settings.name_notes_from_first_line;
                let update_headings_on = rt.settings.update_heading_links;
                let with_times = matches!(rt.settings.file_sort.as_str(), "modified" | "created");
                let cdir = rt.cache_dir();
                let mut persist_active: Option<(String, String)> = None;
                if let Some(v) = rt.vault.as_mut() {
                    let effective_id = v.resolve_edit_path(raw_id);
                    let id = effective_id.as_str();
                    let prev_headings = v.index.notes.get(id).map(|i| i.headings.clone());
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
                            disk_base: if saved { text.to_string() } else { String::new() },
                            is_dirty: !saved,
                            last_saved: if saved { Some(now_ms()) } else { None },
                            conflict: None,
                        },
                    );
                    let all_paths = v.all_notes.clone();
                    v.index.update_note(id, text.to_string(), &all_paths);
                    v.index_revision += 1;
                    if saved {
                        if let Some(info) = v.index.notes.get(id).cloned() {
                            let cdir_bg = cdir.clone();
                            let vroot = v.root.clone();
                            let rel_c = id.to_string();
                            let txt_c = text.to_string();
                            std::thread::spawn(move || {
                                crate::index_cache::upsert_single_note(&cdir_bg, &vroot, &rel_c, &txt_c, &info);
                            });
                        }
                    }

                    // Update [[Note#Old Heading]] fragment links when a single heading is renamed.
                    if update_headings_on {
                        if let (Some(old_hs), Some(new_hs)) =
                            (prev_headings, v.index.notes.get(id).map(|i| i.headings.clone()))
                        {
                            if old_hs.len() == new_hs.len() {
                                let diffs: Vec<(&str, &str)> = old_hs
                                    .iter()
                                    .zip(new_hs.iter())
                                    .filter(|(a, b)| a.level == b.level && a.text != b.text)
                                    .map(|(a, b)| (a.text.as_str(), b.text.as_str()))
                                    .collect();
                                if diffs.len() == 1 {
                                    let (old_h, new_h) = diffs[0];
                                    for other in &all_paths {
                                        let cur_t = v
                                            .documents
                                            .get(other)
                                            .map(|d| d.text.clone())
                                            .or_else(|| v.index.texts.get(other).cloned());
                                        if let Some(t) = cur_t {
                                            if let Some(updated) = heading_links::rewrite_heading_links(&t, id, old_h, new_h) {
                                                if write_atomic(&v.abs(other), &updated).is_ok() {
                                                    if let Some(doc) = v.documents.get_mut(other) {
                                                        doc.text = updated.clone();
                                                        doc.disk_base = updated.clone();
                                                    }
                                                    v.index.update_note(other, updated, &all_paths);
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }

                    // Auto-title placeholder "Untitled*.md" notes from their first line once a newline exists.
                    if auto_title_on && text.contains('\n') && auto_title::is_placeholder_name(id) {
                        if let Some(derived) = auto_title::title_from_content(text) {
                            let dir = paths::dirname(id);
                            let new_rel = unique_vault_path(&v.root, dir, &derived, "md");
                            if new_rel != id && fs::rename(v.abs(id), v.abs(&new_rel)).is_ok() {
                                if let Some(mut doc) = v.documents.remove(id) {
                                    doc.path = new_rel.clone();
                                    v.documents.insert(new_rel.clone(), doc);
                                }
                                for tab in &mut v.tabs {
                                    if tab.path.as_deref() == Some(id) {
                                        tab.path = Some(new_rel.clone());
                                    }
                                }
                                v.record_rename(id, &new_rel);
                                if v.active_path() == Some(new_rel.as_str()) {
                                    persist_active = Some((v.root.to_string_lossy().to_string(), new_rel.clone()));
                                }
                                let scan = scan_vault(&v.root, with_times);
                                v.tree = scan.tree;
                                v.all_notes = scan.notes;
                                v.tree_revision += 1;
                                let all = v.all_notes.clone();
                                v.index.remove_note(id, &all);
                                v.index.update_note(&new_rel, text.to_string(), &all);
                                auto_renamed = Some((id.to_string(), new_rel));
                            }
                        }
                    }
                }
                if let Some((root_key, new_rel)) = persist_active {
                    rt.store.set(format!("activeNote:{root_key}"), &new_rel);
                }
            }
            if let Some((old_p, new_p)) = auto_renamed {
                emit_rename_document(&app, &shared, &old_p, &new_p);
                push_tree(&app, &shared);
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
        "pasteImage" => {
            let name = message.get("name").and_then(|v| v.as_str()).unwrap_or("");
            let mime = message.get("mime").and_then(|v| v.as_str()).unwrap_or("image/png");
            let data = message.get("data").and_then(|v| v.as_str()).unwrap_or("");
            if let Some(link) = save_pasted_attachment(&app, &shared, name, mime, data, None) {
                emit_editor_call(&app, "insertAtCursor", vec![json!(link)]);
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
    v.clear_rename_alias(&rel);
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
        v.clear_rename_alias(&rel);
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
            v.clear_rename_alias(&rel);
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

fn attachment_folder_for(settings: &crate::settings::Settings, note_path: Option<&str>) -> String {
    let base = settings.attachment_folder.trim().trim_matches('/');
    let root_folder = if base.is_empty() { "Attachments" } else { base };
    if settings.attachment_layout == "perNote" {
        if let Some(note) = note_path {
            let (clean, _) = attachments::sanitize_attachment_name(paths::stem(note), "Note");
            return format!("{root_folder}/{clean}");
        }
    }
    root_folder.to_string()
}

fn emit_rename_document(app: &AppHandle, shared: &SharedApp, old_p: &str, new_p: &str) {
    let args = vec![json!(old_p), json!(new_p)];
    emit_editor_call(app, "renameDocument", args.clone());
    let extra_panes: Vec<String> = shared
        .lock()
        .vault
        .as_ref()
        .map(|v| {
            v.layout
                .leaves()
                .into_iter()
                .map(|(pid, _, _, _)| pid)
                .filter(|pid| pid != holocron_core::layout::MAIN_PANE)
                .collect()
        })
        .unwrap_or_default();
    for pid in extra_panes {
        emit_editor_call_pane(app, Some(pid), "renameDocument", args.clone());
    }
}

fn unique_vault_path(root: &std::path::Path, folder: &str, base: &str, ext: &str) -> String {
    let mut n = 0usize;
    loop {
        let stem = if n == 0 {
            base.to_string()
        } else {
            format!("{base} {n}")
        };
        let fname = if ext.is_empty() { stem } else { format!("{stem}.{ext}") };
        let rel = if folder.is_empty() { fname } else { format!("{folder}/{fname}") };
        if !root.join(rel.replace('/', std::path::MAIN_SEPARATOR_STR)).exists() {
            return rel;
        }
        n += 1;
    }
}

fn import_files_into_vault(
    app: &AppHandle,
    shared: &SharedApp,
    files: &[String],
    note_path: Option<&str>,
) -> Vec<String> {
    if files.is_empty() {
        return Vec::new();
    }
    let mut links = Vec::new();
    let mut copied = false;
    {
        let mut rt = shared.lock();
        let settings = rt.settings.clone();
        let with_times = matches!(settings.file_sort.as_str(), "modified" | "created");
        let Some(v) = rt.vault.as_mut() else { return links };
        let active_note = note_path.map(|s| s.to_string()).or_else(|| v.active_path().map(|s| s.to_string()));
        let target_folder = attachment_folder_for(&settings, active_note.as_deref());
        let root_canon = v.root.canonicalize().unwrap_or_else(|_| v.root.clone());

        let mut newly_copied_media: Vec<(String, PathBuf)> = Vec::new();
        for raw in files {
            let src = PathBuf::from(raw);
            if !src.is_file() {
                continue;
            }
            let canon = src.canonicalize().unwrap_or_else(|_| src.clone());
            let rel = if let Ok(stripped) = canon.strip_prefix(&root_canon) {
                stripped.to_string_lossy().replace('\\', "/")
            } else {
                let fname = src.file_name().and_then(|n| n.to_str()).unwrap_or("Attachment");
                let (base, ext) = attachments::sanitize_attachment_name(fname, "Attachment");
                let dest_rel = unique_vault_path(&v.root, &target_folder, &base, &ext);
                let dest_abs = v.abs(&dest_rel);
                if let Some(parent) = dest_abs.parent() {
                    let _ = fs::create_dir_all(parent);
                }
                if fs::copy(&src, &dest_abs).is_ok() {
                    copied = true;
                    if media_index::is_indexable_pdf(&dest_rel) || media_index::is_ocr_image(&dest_rel) {
                        newly_copied_media.push((dest_rel.clone(), dest_abs));
                    }
                    dest_rel
                } else {
                    continue;
                }
            };
            let is_unique = !v
                .attachments
                .iter()
                .any(|a| a != &rel && paths::basename(a).eq_ignore_ascii_case(paths::basename(&rel)));
            links.push(attachments::attachment_link_syntax(&rel, is_unique));
        }

        if copied {
            let scan = scan_vault(&v.root, with_times);
            v.attachments = scan.attachments;
            v.tree = scan.tree;
            v.tree_revision += 1;
        }
        if !newly_copied_media.is_empty() {
            let shared_bg = shared.clone();
            let app_bg = app.clone();
            std::thread::spawn(move || {
                let mut extracted = Vec::new();
                for (rel, abs) in newly_copied_media {
                    if let Some(txt) = media_index::extract_attachment_text(&rel, &abs) {
                        extracted.push((rel, txt));
                    }
                }
                if !extracted.is_empty() {
                    let mut rt = shared_bg.lock();
                    if let Some(v) = rt.vault.as_mut() {
                        for (rel, txt) in extracted {
                            v.index.attachment_texts.insert(rel, txt);
                        }
                        v.index.rebuild_trigram();
                        v.index_revision += 1;
                    }
                    drop(rt);
                    push_state(&app_bg, &shared_bg);
                }
            });
        }
    }
    if copied {
        push_tree(app, shared);
        push_state(app, shared);
    }
    links
}

fn save_pasted_attachment(
    app: &AppHandle,
    shared: &SharedApp,
    name: &str,
    mime: &str,
    b64: &str,
    note_path: Option<&str>,
) -> Option<String> {
    let bytes = base64::engine::general_purpose::STANDARD.decode(b64.trim()).ok()?;
    let raw_name = if attachments::is_generic_pasted_name(name) {
        attachments::pasted_image_name(mime)
    } else {
        name.to_string()
    };
    let (base, ext) = attachments::sanitize_attachment_name(&raw_name, "Pasted image");
    let final_ext = if ext.is_empty() {
        attachments::extension_for_mime(mime).to_string()
    } else {
        ext
    };

    let (link, saved_rel, saved_abs, auto_ocr) = {
        let mut rt = shared.lock();
        let settings = rt.settings.clone();
        let with_times = matches!(settings.file_sort.as_str(), "modified" | "created");
        let v = rt.vault.as_mut()?;
        let active_note = note_path.map(|s| s.to_string()).or_else(|| v.active_path().map(|s| s.to_string()));
        let folder = attachment_folder_for(&settings, active_note.as_deref());
        let rel = unique_vault_path(&v.root, &folder, &base, &final_ext);
        let abs = v.abs(&rel);
        if let Some(parent) = abs.parent() {
            let _ = fs::create_dir_all(parent);
        }
        fs::write(&abs, &bytes).ok()?;
        let scan = scan_vault(&v.root, with_times);
        v.attachments = scan.attachments;
        v.tree_revision += 1;
        let is_unique = v
            .attachments
            .iter()
            .filter(|a| paths::basename(a).eq_ignore_ascii_case(paths::basename(&rel)))
            .count()
            <= 1;
        let syntax = attachments::attachment_link_syntax(&rel, is_unique);
        (syntax, rel, abs, settings.auto_ocr_on_paste)
    };

    // Optional local WinRT OCR callout on pasted screenshots (100% offline).
    let mut final_insert = link;
    if media_index::is_ocr_image(&saved_rel) {
        if auto_ocr {
            if let Some(ocr_text) = media_index::extract_attachment_text(&saved_rel, &saved_abs) {
                {
                    let mut rt = shared.lock();
                    if let Some(v) = rt.vault.as_mut() {
                        v.index.attachment_texts.insert(saved_rel.clone(), ocr_text.clone());
                        v.index.rebuild_trigram();
                        v.index_revision += 1;
                    }
                }
                let quoted = ocr_text
                    .lines()
                    .map(|l| format!("> {l}"))
                    .collect::<Vec<_>>()
                    .join("\n");
                final_insert = format!("{final_insert}\n\n> [!note]- OCR Text\n{quoted}\n");
            }
        } else {
            // Still index pasted screenshots in the background so they become searchable immediately.
            let shared_bg = shared.clone();
            let app_bg = app.clone();
            let rel_bg = saved_rel.clone();
            let abs_bg = saved_abs.clone();
            std::thread::spawn(move || {
                if let Some(ocr_text) = media_index::extract_attachment_text(&rel_bg, &abs_bg) {
                    let mut rt = shared_bg.lock();
                    if let Some(v) = rt.vault.as_mut() {
                        v.index.attachment_texts.insert(rel_bg, ocr_text);
                        v.index.rebuild_trigram();
                        v.index_revision += 1;
                    }
                    drop(rt);
                    push_state(&app_bg, &shared_bg);
                }
            });
        }
    }

    push_state(app, shared);
    Some(final_insert)
}

fn rename_vault_attachment(
    app: &AppHandle,
    shared: &SharedApp,
    from_rel: &str,
    raw_new: &str,
) -> Option<String> {
    let (base, ext) = attachments::sanitize_attachment_name(raw_new, "");
    if base.is_empty() {
        return None;
    }
    let old_ext = from_rel.rsplit('.').next().unwrap_or("");
    let final_ext = if ext.is_empty() { old_ext } else { &ext };
    let fname = if final_ext.is_empty() {
        base
    } else {
        format!("{base}.{final_ext}")
    };
    let dir = paths::dirname(from_rel);
    let to_rel = if dir.is_empty() {
        fname
    } else {
        format!("{dir}/{fname}")
    };
    if to_rel == from_rel {
        return Some(to_rel);
    }

    let ok = {
        let mut rt = shared.lock();
        let with_times = matches!(rt.settings.file_sort.as_str(), "modified" | "created");
        let keep_history = rt.settings.keep_history;
        let v = rt.vault.as_mut()?;
        let old_abs = v.abs(from_rel);
        let new_abs = v.abs(&to_rel);
        if !old_abs.exists() || new_abs.exists() {
            return None;
        }
        fs::rename(&old_abs, &new_abs).ok()?;
        let scan = scan_vault(&v.root, with_times);
        v.attachments = scan.attachments;
        v.tree_revision += 1;
        v.rewrite_vault_links(from_rel, &to_rel, keep_history);
        true
    };
    if ok {
        emit_editor_call(app, "refreshImages", vec![]);
        push_state(app, shared);
        Some(to_rel)
    } else {
        None
    }
}

fn ensure_doc_loaded(v: &mut crate::vault::Vault, rel_path: &str) -> Option<String> {
    if !paths::is_note(rel_path) {
        return None;
    }
    if let Some(doc) = v.documents.get(rel_path) {
        return Some(doc.text.clone());
    }
    let abs = v.abs(rel_path);
    let disk = fs::read_to_string(&abs).ok()?;
    v.documents.insert(
        rel_path.to_string(),
        OpenDoc {
            path: rel_path.to_string(),
            text: disk.clone(),
            disk_base: disk.clone(),
            is_dirty: false,
            last_saved: file_stat_ms(&abs).1,
            conflict: None,
        },
    );
    Some(disk)
}

#[allow(clippy::too_many_arguments)]
fn split_and_show(
    app: &AppHandle,
    shared: &SharedApp,
    target: &str,
    direction: &str,
    path: Option<String>,
    before: bool,
    linked: Option<bool>,
    mode: Option<String>,
) {
    let new_id = format!("pane-{}", &uuid::Uuid::new_v4().to_string()[..8]);
    let split_ok = {
        let mut rt = shared.lock();
        if let Some(v) = rt.vault.as_mut() {
            if let Some(ref p) = path {
                let _ = ensure_doc_loaded(v, p);
            }
            if v.layout.split_pane(target, direction, new_id.clone(), path.clone(), before, linked, mode) {
                let key = format!("layout:{}", v.root.to_string_lossy());
                let layout = v.layout.clone();
                rt.store.set(key, &layout);
                true
            } else {
                false
            }
        } else {
            false
        }
    };
    if split_ok {
        push_state(app, shared);
    }
}

pub fn refresh_jump_list_async(shared: &SharedApp) {
    let notes: Vec<(String, String)> = {
        let rt = shared.lock();
        rt.vault
            .as_ref()
            .map(|v| {
                v.recent_notes
                    .iter()
                    .take(8)
                    .map(|rel| (paths::stem(rel).to_string(), v.abs(rel).to_string_lossy().to_string()))
                    .collect()
            })
            .unwrap_or_default()
    };
    std::thread::spawn(move || {
        jump_list::update_jump_list(&notes);
    });
}

pub fn handle_launch_args(app: &AppHandle, shared: &SharedApp, args: &LaunchArgs, is_initial: bool) {
    let show_main = || {
        if let Some(win) = app.get_webview_window("main") {
            let _ = win.unminimize();
            let _ = win.show();
            let _ = win.set_focus();
        }
    };

    if args.capture {
        capture::show_capture_window(app, shared);
        if !args.new_note && !args.today && args.open.is_none() {
            return;
        }
    }
    if args.today {
        show_main();
        open_daily_for(app, shared, Local::now().date_naive(), false);
    }
    if args.new_note {
        show_main();
        if let Some(rel) = create_untitled_note(shared, "", "") {
            push_tree(app, shared);
            open_note(app, shared, &rel, false);
            emit_editor_call(app, "focus", vec![]);
        }
    }
    if let Some(ref wanted_vault) = args.vault {
        let matched_root = {
            let rt = shared.lock();
            rt.recent_vaults.iter().find(|r| {
                r.eq_ignore_ascii_case(wanted_vault)
                    || PathBuf::from(r)
                        .file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|name| name.eq_ignore_ascii_case(wanted_vault))
            })
            .cloned()
        };
        if let Some(root) = matched_root {
            let already_open = shared
                .lock()
                .vault
                .as_ref()
                .is_some_and(|v| v.root.to_string_lossy().eq_ignore_ascii_case(&root));
            if !already_open {
                open_vault_async(app.clone(), shared.clone(), root);
            }
        }
    }
    if let Some(ref raw_file) = args.open {
        show_main();
        let pb = PathBuf::from(raw_file);
        if pb.is_absolute() {
            if let Ok(canon) = pb.canonicalize() {
                let rel_match = {
                    let rt = shared.lock();
                    rt.vault.as_ref().and_then(|v| {
                        let root_c = v.root.canonicalize().ok()?;
                        let stripped = canon.strip_prefix(&root_c).ok()?;
                        Some(stripped.to_string_lossy().replace('\\', "/"))
                    })
                };
                if let Some(rel) = rel_match {
                    open_note(app, shared, &rel, false);
                }
            }
        } else {
            // Vault-relative note path from a `holocron://open?file=...` deep link.
            let clean = raw_file.replace('\\', "/");
            let resolved = shared
                .lock()
                .vault
                .as_ref()
                .and_then(|v| v.index.resolve_link(&clean))
                .unwrap_or(clean);
            open_note(app, shared, &resolved, false);
        }
    }
    if !is_initial && !args.has_actions() && !args.hidden {
        show_main();
    }
}

pub fn trigger_today(app: &AppHandle, shared: &SharedApp) {
    open_daily_for(app, shared, Local::now().date_naive(), false);
}

pub fn trigger_new_note(app: &AppHandle, shared: &SharedApp) {
    if let Some(rel) = create_untitled_note(shared, "", "") {
        push_tree(app, shared);
        open_note(app, shared, &rel, false);
        emit_editor_call(app, "focus", vec![]);
    }
}

fn attachment_log_path(root: &std::path::Path) -> PathBuf {
    root.join(".holocron").join("attachment-log.json")
}

fn read_attachment_log(root: &std::path::Path) -> Vec<AttachmentLogEntry> {
    fs::read_to_string(attachment_log_path(root))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn write_attachment_log(root: &std::path::Path, entries: &[AttachmentLogEntry]) {
    if let Ok(json) = serde_json::to_string_pretty(entries) {
        let _ = write_atomic(&attachment_log_path(root), &json);
    }
}

fn append_attachment_log(root: &std::path::Path, kind: &str, summary: &str, moves: Vec<AttachmentMove>) {
    let mut entries = read_attachment_log(root);
    entries.push(AttachmentLogEntry {
        id: uuid::Uuid::new_v4().to_string(),
        date: Local::now().to_rfc3339(),
        kind: kind.to_string(),
        summary: summary.to_string(),
        moves,
        undone: false,
    });
    if entries.len() > 50 {
        let drain = entries.len() - 50;
        entries.drain(0..drain);
    }
    write_attachment_log(root, &entries);
}

fn count_files_recursive(path: &std::path::Path) -> usize {
    let Ok(rd) = fs::read_dir(path) else { return 0 };
    let mut total = 0usize;
    for entry in rd.flatten() {
        let p = entry.path();
        if p.is_dir() {
            total += count_files_recursive(&p);
        } else if p.is_file() {
            total += 1;
        }
    }
    total
}
