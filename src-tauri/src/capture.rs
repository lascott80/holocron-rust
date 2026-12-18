//! Quick Capture floating window (`capture.html`) and system-wide global shortcut (`Win+Alt+N`).

use std::fs;

use chrono::{Local, Timelike};
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

use holocron_core::daily_notes;
use holocron_core::paths;
use holocron_core::vault_scan::scan_vault;

use crate::ipc::{QuickCaptureView, CH_UI};
use crate::vault::{emit_editor_call, now_ms, push_state, push_tree, write_atomic, SharedApp};

pub const CAPTURE_WINDOW_LABEL: &str = "capture";

pub fn capture_info(shared: &SharedApp) -> Value {
    let rt = shared.lock();
    let today = Local::now().date_naive();
    let daily_path = daily_notes::daily_note_path(
        today,
        &rt.settings.daily_note_folder,
        &rt.settings.daily_note_format,
    );
    let inbox_path = if rt.settings.quick_capture_inbox.trim().is_empty() {
        "Inbox.md".to_string()
    } else {
        rt.settings.quick_capture_inbox.clone()
    };
    json!({
        "vaultName": rt.vault.as_ref().map(|v| v.name()),
        "target": rt.settings.quick_capture_target,
        "dailyPath": rt.vault.as_ref().map(|_| daily_path),
        "inboxPath": rt.vault.as_ref().map(|_| inbox_path),
        "isDark": rt.is_dark(),
        "settings": rt.settings,
    })
}

pub fn show_capture_window(app: &AppHandle, shared: &SharedApp) {
    let info = capture_info(shared);
    if let Some(win) = app.get_webview_window(CAPTURE_WINDOW_LABEL) {
        let _ = win.center();
        let _ = win.show();
        let _ = win.set_focus();
        let _ = win.emit(CH_UI, json!({ "type": "capture", "info": info, "reset": false }));
        return;
    }

    if let Ok(win) = WebviewWindowBuilder::new(
        app,
        CAPTURE_WINDOW_LABEL,
        WebviewUrl::App("capture.html".into()),
    )
    .title("Quick Capture — Holocron")
    .inner_size(520.0, 260.0)
    .resizable(false)
    .decorations(false)
    .always_on_top(true)
    .skip_taskbar(true)
    .center()
    .build()
    {
        let _ = win.show();
        let _ = win.set_focus();
        let _ = win.emit(CH_UI, json!({ "type": "capture", "info": info, "reset": false }));
    }
}

pub fn hide_capture_window(app: &AppHandle, shared: &SharedApp, discard: bool) {
    if let Some(win) = app.get_webview_window(CAPTURE_WINDOW_LABEL) {
        if discard {
            let info = capture_info(shared);
            let _ = win.emit(CH_UI, json!({ "type": "capture", "info": info, "reset": true }));
        }
        let _ = win.hide();
    }
}

/// Appends `- HH:MM <text>` (with indented continuation lines) to the daily note or inbox note.
pub fn save_capture(app: &AppHandle, shared: &SharedApp, text: &str, target: &str) -> Value {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return json!({ "ok": false, "error": "Nothing to capture." });
    }

    let now = Local::now();
    let time_str = format!("{:02}:{:02}", now.hour(), now.minute());
    let mut lines = trimmed.lines();
    let first = lines.next().unwrap_or("");
    let mut bullet = format!("- {time_str} {first}");
    for cont in lines {
        bullet.push('\n');
        if !cont.is_empty() {
            bullet.push_str("  ");
            bullet.push_str(cont);
        }
    }

    let (result_path, active_refresh, created_new) = {
        let mut rt = shared.lock();
        let settings = rt.settings.clone();
        let with_times = matches!(settings.file_sort.as_str(), "modified" | "created");
        let Some(v) = rt.vault.as_mut() else {
            return json!({ "ok": false, "error": "Open a vault first." });
        };

        let rel = if target == "inbox" {
            let clean = settings.quick_capture_inbox.trim().trim_matches('/');
            if clean.is_empty() {
                "Inbox.md".to_string()
            } else if paths::is_note(clean) {
                clean.to_string()
            } else {
                format!("{clean}.md")
            }
        } else {
            daily_notes::daily_note_path(
                now.date_naive(),
                &settings.daily_note_folder,
                &settings.daily_note_format,
            )
        };

        let abs = v.abs(&rel);
        let existed = abs.exists();
        let existing_text = v
            .documents
            .get(&rel)
            .map(|d| d.text.clone())
            .or_else(|| fs::read_to_string(&abs).ok())
            .unwrap_or_else(|| {
                let title = paths::stem(&rel);
                if target != "inbox" && !settings.daily_note_template.is_empty() {
                    fs::read_to_string(v.abs(&settings.daily_note_template))
                        .map(|raw| {
                            daily_notes::render_placeholders(
                                &raw,
                                title,
                                now.date_naive(),
                                &settings.daily_note_format,
                            )
                        })
                        .unwrap_or_else(|_| format!("# {title}\n"))
                } else {
                    format!("# {title}\n")
                }
            });

        let eol = if existing_text.contains("\r\n") { "\r\n" } else { "\n" };
        let bullet_eol = bullet.replace('\n', eol);
        let updated = if existing_text.trim().is_empty() {
            format!("{bullet_eol}{eol}")
        } else if existing_text.ends_with('\n') {
            format!("{existing_text}{bullet_eol}{eol}")
        } else {
            format!("{existing_text}{eol}{bullet_eol}{eol}")
        };

        if let Err(err) = write_atomic(&abs, &updated) {
            return json!({ "ok": false, "error": format!("Couldn’t write capture: {err}") });
        }
        if settings.keep_history {
            v.history.record(&rel, &updated);
        }
        if let Some(doc) = v.documents.get_mut(&rel) {
            doc.text = updated.clone();
            doc.disk_base = updated.clone();
            doc.is_dirty = false;
            doc.last_saved = Some(now_ms());
        }
        if !existed {
            let scan = scan_vault(&v.root, with_times);
            v.tree = scan.tree;
            v.all_notes = scan.notes;
            v.tree_revision += 1;
        }
        let all = v.all_notes.clone();
        v.index.update_note(&rel, updated.clone(), &all);
        v.index_revision += 1;
        let refresh = if v.active_path() == Some(rel.as_str()) {
            Some((rel.clone(), updated))
        } else {
            None
        };
        (rel, refresh, !existed)
    };

    if created_new {
        push_tree(app, shared);
    }
    if let Some((p, t)) = active_refresh {
        emit_editor_call(app, "setDocument", vec![json!(t), json!(p)]);
    }
    hide_capture_window(app, shared, true);
    push_state(app, shared);
    json!({ "ok": true, "path": result_path })
}

/// Registers (or unregisters) the system-wide Quick Capture hotkey via `tauri-plugin-global-shortcut`.
pub fn register_capture_shortcut(app: &AppHandle, shared: &SharedApp, suspended: bool) {
    let _ = app.global_shortcut().unregister_all();

    let (enabled, raw_shortcut) = {
        let rt = shared.lock();
        (rt.settings.quick_capture_enabled, rt.settings.quick_capture_shortcut.clone())
    };

    if !enabled || suspended {
        shared.lock().quick_capture_status = QuickCaptureView {
            registered: false,
            error: None,
        };
        push_state(app, shared);
        return;
    }

    let app_cb = app.clone();
    let shared_cb = shared.clone();
    let res = app.global_shortcut().on_shortcut(raw_shortcut.as_str(), move |_app, _sc, event| {
        if event.state == ShortcutState::Pressed {
            show_capture_window(&app_cb, &shared_cb);
        }
    });

    let status = match res {
        Ok(()) => QuickCaptureView {
            registered: true,
            error: None,
        },
        Err(err) => QuickCaptureView {
            registered: false,
            error: Some(format!("Couldn’t register shortcut “{raw_shortcut}”: {err}")),
        },
    };
    shared.lock().quick_capture_status = status;
    push_state(app, shared);
}
