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
mod log;
mod media_index;
mod page_title;
mod settings;
mod snippets;
mod spellcheck;
mod store;
mod updater;
mod vault;

use std::sync::Arc;
use std::time::Instant;

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    LogicalPosition, LogicalSize, Manager, Position, Size, Theme, WindowEvent,
};
use tauri_plugin_autostart::MacosLauncher;

use crate::launch_args::parse_launch_args;
use crate::vault::{open_vault_async, push_state, AppRuntime, SharedApp};

const WINDOW_BOUNDS_KEY: &str = "windowBounds";

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SavedWindowBounds {
    x: Option<i32>,
    y: Option<i32>,
    width: u32,
    height: u32,
    maximized: Option<bool>,
}

/// Tracks the main window's latest logical bounds from `Resized`/`Moved` event payloads
/// without ever calling blocking `window.*` getters synchronously inside `on_window_event`.
#[derive(Debug, Clone)]
struct LiveBounds {
    scale: f64,
    bounds: SavedWindowBounds,
}

pub fn apply_window_theme(window: &tauri::WebviewWindow, is_dark: bool) {
    #[cfg(windows)]
    {
        let _ = window_vibrancy::apply_tabbed(window, Some(is_dark));
    }
    #[cfg(not(windows))]
    {
        let _ = (window, is_dark);
    }
}

pub fn run() {
    let launched_at = Instant::now();
    let initial_args = parse_launch_args(std::env::args());
    let shared: SharedApp = Arc::new(Mutex::new(AppRuntime::new(launched_at)));
    let live_bounds = Arc::new(Mutex::new(LiveBounds {
        scale: 1.0,
        bounds: SavedWindowBounds {
            x: None,
            y: None,
            width: 1280,
            height: 820,
            maximized: Some(false),
        },
    }));

    let shared_for_single = shared.clone();
    let shared_for_protocol = shared.clone();
    let shared_for_setup = shared.clone();
    let shared_for_events = shared.clone();
    let bounds_for_setup = live_bounds.clone();
    let bounds_for_events = live_bounds.clone();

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
            let vault_info = shared_for_protocol
                .lock()
                .vault
                .as_ref()
                .map(|v| (v.root.clone(), v.attachments.clone()));
            assets::handle_asset_request(vault_info, request)
        })
        .invoke_handler(tauri::generate_handler![
            commands::holocron_command,
            commands::holocron_editor_message,
        ])
        .setup(move |app| {
            log::info(&format!(
                "Holocron {} started (tauri setup in {}ms)",
                env!("CARGO_PKG_VERSION"),
                launched_at.elapsed().as_millis()
            ));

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
                // Detect initial OS light/dark theme and scale factor before the event loop starts.
                if let Ok(theme) = window.theme() {
                    shared_for_setup.lock().os_is_dark = matches!(theme, Theme::Dark);
                }
                if let Ok(scale) = window.scale_factor() {
                    bounds_for_setup.lock().scale = scale.max(0.5);
                }
                let is_dark = shared_for_setup.lock().is_dark();
                apply_window_theme(&window, is_dark);

                // Read saved bounds and drop the mutex BEFORE calling any Win32 window mutations.
                let saved_bounds = shared_for_setup
                    .lock()
                    .store
                    .get::<SavedWindowBounds>(WINDOW_BOUNDS_KEY);
                if let Some(saved) = saved_bounds {
                    bounds_for_setup.lock().bounds = saved.clone();
                    let w = saved.width.max(720);
                    let h = saved.height.max(480);
                    let _ = window.set_size(Size::Logical(LogicalSize::new(w as f64, h as f64)));
                    if let (Some(x), Some(y)) = (saved.x, saved.y) {
                        if x > -4000 && x < 8000 && y > -2000 && y < 4000 {
                            let _ = window.set_position(Position::Logical(LogicalPosition::new(x as f64, y as f64)));
                        }
                    }
                    if saved.maximized == Some(true) {
                        let _ = window.maximize();
                    }
                }

                if !start_hidden {
                    let win_show = window.clone();
                    std::thread::spawn(move || {
                        std::thread::sleep(std::time::Duration::from_millis(90));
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

            // Register global Quick Capture shortcut and start background update checks.
            capture::register_capture_shortcut(app.handle(), &shared_for_setup, false);
            updater::start_background_checks(app.handle().clone(), shared_for_setup.clone());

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

            // Reopen last vault asynchronously (or HOLOCRON_OPEN_VAULT for isolated smoke/screenshot runs).
            let launch_vault = std::env::var("HOLOCRON_OPEN_VAULT")
                .ok()
                .filter(|s| !s.trim().is_empty());
            let last_vault = launch_vault.or_else(|| {
                let rt = shared_for_setup.lock();
                if rt.settings.reopen_last_vault {
                    rt.recent_vaults.first().cloned()
                } else {
                    None
                }
            });
            if let Some(root) = last_vault {
                open_vault_async(app.handle().clone(), shared_for_setup.clone(), root);
            }

            if initial_args.has_actions() {
                commands::handle_launch_args(app.handle(), &shared_for_setup, &initial_args, true);
            }

            Ok(())
        })
        .on_window_event(move |window, event| {
            if window.label() != "main" {
                return;
            }
            // IMPORTANT: Never call blocking `window.*` getters synchronously here —
            // `on_window_event` runs inside tao's main Win32 event loop.
            match event {
                WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                    bounds_for_events.lock().scale = (*scale_factor).max(0.5);
                }
                WindowEvent::Resized(size) => {
                    if size.width > 0 && size.height > 0 {
                        let mut lb = bounds_for_events.lock();
                        let scale = lb.scale;
                        lb.bounds.width = ((size.width as f64) / scale).round().max(720.0) as u32;
                        lb.bounds.height = ((size.height as f64) / scale).round().max(480.0) as u32;
                    }
                }
                WindowEvent::Moved(pos) => {
                    if pos.x > -10000 && pos.y > -10000 {
                        let mut lb = bounds_for_events.lock();
                        let scale = lb.scale;
                        lb.bounds.x = Some(((pos.x as f64) / scale).round() as i32);
                        lb.bounds.y = Some(((pos.y as f64) / scale).round() as i32);
                    }
                }
                WindowEvent::ThemeChanged(theme) => {
                    let is_dark = {
                        let mut rt = shared_for_events.lock();
                        rt.os_is_dark = matches!(theme, Theme::Dark);
                        rt.is_dark()
                    };
                    let app_h = window.app_handle().clone();
                    let shared_t = shared_for_events.clone();
                    std::thread::spawn(move || {
                        if let Some(wv) = app_h.get_webview_window("main") {
                            apply_window_theme(&wv, is_dark);
                        }
                        push_state(&app_h, &shared_t);
                    });
                }
                WindowEvent::Focused(false) => {
                    let shared_f = shared_for_events.clone();
                    std::thread::spawn(move || {
                        shared_f.lock().save_all();
                    });
                }
                WindowEvent::CloseRequested { api, .. } => {
                    let snapshot_bounds = bounds_for_events.lock().bounds.clone();
                    let run_in_bg = {
                        let mut rt = shared_for_events.lock();
                        rt.store.set(WINDOW_BOUNDS_KEY, &snapshot_bounds);
                        rt.save_all();
                        rt.settings.run_in_background
                    };
                    if run_in_bg {
                        api.prevent_close();
                        let _ = window.hide();
                    }
                }
                _ => {}
            }
        })
        .run(tauri::generate_context!())
        .expect("error while running Holocron");
}
