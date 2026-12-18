//! Holocron Tauri v2 application entry point.

mod assets;
mod capture;
mod commands;
mod exporter;
mod fonts;
mod history;
mod index_cache;
mod ipc;
mod jump_list;
mod launch_args;
mod page_title;
mod settings;
mod snippets;
mod spellcheck;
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
use tauri_plugin_autostart::MacosLauncher;

use crate::launch_args::parse_launch_args;
use crate::vault::{open_vault_async, push_state, AppRuntime, SharedApp};

pub fn run() {
    let launched_at = Instant::now();
    let initial_args = parse_launch_args(std::env::args());
    let shared: SharedApp = Arc::new(Mutex::new(AppRuntime::new(launched_at)));
    let shared_for_single = shared.clone();
    let shared_for_protocol = shared.clone();
    let shared_for_setup = shared.clone();
    let shared_for_close = shared.clone();

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_autostart::init(
            MacosLauncher::LaunchAgent,
            Some(vec!["--hidden"]),
        ))
        .plugin(tauri_plugin_single_instance::init(move |app, argv, _cwd| {
            let args = parse_launch_args(&argv);
            commands::handle_launch_args(app, &shared_for_single, &args, false);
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

            let start_hidden = {
                let rt = shared_for_setup.lock();
                rt.settings.run_in_background
                    && (initial_args.hidden
                        || (initial_args.capture
                            && !initial_args.new_note
                            && !initial_args.today
                            && initial_args.open.is_none()))
            };

            if let Some(window) = app.get_webview_window("main") {
                #[cfg(windows)]
                {
                    let is_dark = shared_for_setup.lock().is_dark();
                    let _ = window_vibrancy::apply_tabbed(&window, Some(is_dark));
                }

                if !start_hidden {
                    let win_show = window.clone();
                    std::thread::spawn(move || {
                        std::thread::sleep(std::time::Duration::from_millis(100));
                        let _ = win_show.show();
                    });
                }

                // System tray icon with Quick Capture, Today's Note, New Note, Open, and Quit.
                if let (Ok(capture_i), Ok(today_i), Ok(new_i), Ok(open_i), Ok(quit_i)) = (
                    MenuItem::with_id(app, "capture", "Quick Capture", true, None::<&str>),
                    MenuItem::with_id(app, "today", "Today’s Note", true, None::<&str>),
                    MenuItem::with_id(app, "new_note", "New Note", true, None::<&str>),
                    MenuItem::with_id(app, "open", "Open Holocron", true, None::<&str>),
                    MenuItem::with_id(app, "quit", "Quit Holocron", true, None::<&str>),
                ) {
                    if let Ok(menu) = Menu::with_items(app, &[&capture_i, &today_i, &new_i, &open_i, &quit_i]) {
                        let shared_menu = shared_for_setup.clone();
                        let mut builder = TrayIconBuilder::new()
                            .tooltip("Holocron")
                            .menu(&menu)
                            .on_menu_event(move |app, event| {
                                let show = || {
                                    if let Some(win) = app.get_webview_window("main") {
                                        let _ = win.unminimize();
                                        let _ = win.show();
                                        let _ = win.set_focus();
                                    }
                                };
                                match event.id.as_ref() {
                                    "capture" => capture::show_capture_window(app, &shared_menu),
                                    "today" => {
                                        show();
                                        commands::trigger_today(app, &shared_menu);
                                    }
                                    "new_note" => {
                                        show();
                                        commands::trigger_new_note(app, &shared_menu);
                                    }
                                    "open" => show(),
                                    "quit" => {
                                        shared_menu.lock().save_all();
                                        app.exit(0);
                                    }
                                    _ => {}
                                }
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

            // Register global Quick Capture shortcut.
            capture::register_capture_shortcut(app.handle(), &shared_for_setup, false);

            // Load Windows native spellcheck languages & Jump List off the critical path.
            let app_bg = app.handle().clone();
            let shared_bg = shared_for_setup.clone();
            std::thread::spawn(move || {
                let settings = shared_bg.lock().settings.clone();
                let sp = spellcheck::spelling_view(&settings);
                shared_bg.lock().spelling = sp;
                push_state(&app_bg, &shared_bg);
                commands::refresh_jump_list_async(&shared_bg);
            });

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

            if initial_args.has_actions() {
                commands::handle_launch_args(app.handle(), &shared_for_setup, &initial_args, true);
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
