//! Holocron Tauri v2 application entry point.

mod assets;
mod commands;
mod fonts;
mod history;
mod index_cache;
mod ipc;
mod page_title;
mod settings;
mod snippets;
mod store;
mod vault;

use std::sync::Arc;
use std::time::Instant;

use parking_lot::Mutex;
use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    Manager, WindowEvent,
};

use crate::vault::{open_vault_async, AppRuntime, SharedApp};

pub fn run() {
    let launched_at = Instant::now();
    let shared: SharedApp = Arc::new(Mutex::new(AppRuntime::new(launched_at)));
    let shared_for_protocol = shared.clone();
    let shared_for_setup = shared.clone();
    let shared_for_close = shared.clone();

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            if let Some(win) = app.get_webview_window("main") {
                let _ = win.unminimize();
                let _ = win.show();
                let _ = win.set_focus();
            }
        }))
        .manage(shared)
        .register_uri_scheme_protocol("holocron-asset", move |_ctx, request| {
            let root = shared_for_protocol
                .lock()
                .vault
                .as_ref()
                .map(|v| v.root.clone());
            assets::handle_asset_request(root, request)
        })
        .invoke_handler(tauri::generate_handler![
            commands::holocron_command,
            commands::holocron_editor_message,
        ])
        .setup(move |app| {
            eprintln!(
                "[holocron-rust] tauri setup reached in {}ms",
                launched_at.elapsed().as_millis()
            );

            if let Some(window) = app.get_webview_window("main") {
                #[cfg(windows)]
                {
                    let is_dark = shared_for_setup.lock().is_dark();
                    let _ = window_vibrancy::apply_tabbed(&window, Some(is_dark));
                }

                // Show window promptly even if the welcome screen is displayed (no vault open).
                let win_show = window.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_millis(120));
                    let _ = win_show.show();
                });

                // System tray icon for background mode.
                if let Ok(open_item) = MenuItem::with_id(app, "open", "Open Holocron", true, None::<&str>) {
                    if let Ok(quit_item) = MenuItem::with_id(app, "quit", "Quit Holocron", true, None::<&str>) {
                        if let Ok(menu) = Menu::with_items(app, &[&open_item, &quit_item]) {
                            let mut builder = TrayIconBuilder::new()
                                .tooltip("Holocron")
                                .menu(&menu)
                                .on_menu_event(|app, event| match event.id.as_ref() {
                                    "open" => {
                                        if let Some(win) = app.get_webview_window("main") {
                                            let _ = win.unminimize();
                                            let _ = win.show();
                                            let _ = win.set_focus();
                                        }
                                    }
                                    "quit" => {
                                        app.exit(0);
                                    }
                                    _ => {}
                                })
                                .on_tray_icon_event(|tray, event| {
                                    if let TrayIconEvent::Click {
                                        button: MouseButton::Left,
                                        button_state: MouseButtonState::Up,
                                        ..
                                    } = event
                                    {
                                        if let Some(win) = tray.app_handle().get_webview_window("main") {
                                            let _ = win.unminimize();
                                            let _ = win.show();
                                            let _ = win.set_focus();
                                        }
                                    }
                                });
                            if let Some(icon) = app.default_window_icon() {
                                builder = builder.icon(icon.clone());
                            }
                            let _ = builder.build(app);
                        }
                    }
                }
            }

            // Reopen last vault asynchronously (never blocks window creation!).
            let last_vault = {
                let rt = shared_for_setup.lock();
                if rt.settings.reopen_last_vault {
                    rt.recent_vaults.first().cloned()
                } else {
                    None
                }
            };
            if let Some(root) = last_vault {
                open_vault_async(app.handle().clone(), shared_for_setup.clone(), root);
            }

            Ok(())
        })
        .on_window_event(move |window, event| {
            if window.label() == "main" {
                if let WindowEvent::CloseRequested { api, .. } = event {
                    let run_in_bg = {
                        let mut rt = shared_for_close.lock();
                        rt.save_all();
                        rt.settings.run_in_background
                    };
                    if run_in_bg {
                        api.prevent_close();
                        let _ = window.hide();
                    }
                }
            }
        })
        .run(tauri::generate_context!())
        .expect("error while running Holocron");
}
