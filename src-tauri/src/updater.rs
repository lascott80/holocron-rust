//! GitHub Releases auto-updater (`lascott80/holocron-rust`), mirroring `src/main/updater.ts`.
//! Checks `releases/latest` 15s after launch and every 6h, downloads the matching
//! x64/arm64 NSIS installer on user confirmation, and launches it silently on Restart Now.

use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

use serde_json::Value;
use tauri::AppHandle;

use crate::ipc::UpdateView;
use crate::log;
use crate::vault::{now_ms, push_state, SharedApp};

const REPO: &str = "lascott80/holocron-rust";
const SKIPPED_KEY: &str = "skippedUpdateVersion";

#[derive(Debug, Clone)]
pub struct UpdaterState {
    pub view: UpdateView,
    pub download_url: Option<String>,
    pub downloaded_installer: Option<PathBuf>,
}

impl UpdaterState {
    pub fn new() -> Self {
        Self {
            view: UpdateView {
                status: "idle".into(),
                current_version: env!("CARGO_PKG_VERSION").to_string(),
                show_prompt: false,
                message: None,
                version: None,
                release_notes: None,
                percent: None,
                error: None,
                last_checked: None,
            },
            download_url: None,
            downloaded_installer: None,
        }
    }
}

pub fn release_page_url(version: Option<&str>) -> String {
    match version {
        Some(v) if !v.trim().is_empty() => {
            let clean = v.trim().trim_start_matches('v');
            format!("https://github.com/{REPO}/releases/tag/v{clean}")
        }
        _ => format!("https://github.com/{REPO}/releases"),
    }
}

/// Starts periodic background update checks (15s after launch, then every 6h).
pub fn start_background_checks(app: AppHandle, shared: SharedApp) {
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(15));
        loop {
            let enabled = shared.lock().settings.check_for_updates;
            if enabled {
                check_for_updates(app.clone(), shared.clone(), false);
            }
            std::thread::sleep(Duration::from_secs(6 * 60 * 60));
        }
    });
}

pub fn check_for_updates(app: AppHandle, shared: SharedApp, manual: bool) {
    {
        let mut rt = shared.lock();
        rt.updater.view.status = "checking".into();
        rt.updater.view.error = None;
        rt.updater.view.message = None;
        if manual {
            rt.updater.view.show_prompt = true;
        }
    }
    push_state(&app, &shared);

    std::thread::spawn(move || {
        let url = format!("https://api.github.com/repos/{REPO}/releases/latest");
        let tls = ureq::tls::TlsConfig::builder()
            .provider(ureq::tls::TlsProvider::NativeTls)
            .build();
        let agent = ureq::Agent::config_builder()
            .tls_config(tls)
            .timeout_global(Some(Duration::from_secs(10)))
            .build()
            .new_agent();

        let resp = agent
            .get(&url)
            .header("User-Agent", format!("Holocron/{}", env!("CARGO_PKG_VERSION")))
            .header("Accept", "application/vnd.github+json")
            .call();

        let checked_at = now_ms();
        match resp.and_then(|mut r| r.body_mut().read_to_string()) {
            Ok(body) => {
                if let Ok(json) = serde_json::from_str::<Value>(&body) {
                    let tag = json.get("tag_name").and_then(|v| v.as_str()).unwrap_or("");
                    let latest = tag.trim_start_matches('v').to_string();
                    let current = env!("CARGO_PKG_VERSION");
                    let notes = json
                        .get("body")
                        .and_then(|v| v.as_str())
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty());

                    let arch_hint = if cfg!(target_arch = "aarch64") { "arm64" } else { "x64" };
                    let installer_url = json
                        .get("assets")
                        .and_then(|a| a.as_array())
                        .and_then(|arr| {
                            arr.iter().find_map(|item| {
                                let name = item.get("name")?.as_str()?.to_ascii_lowercase();
                                if name.ends_with(".exe") && name.contains(arch_hint) {
                                    item.get("browser_download_url")?.as_str().map(|s| s.to_string())
                                } else {
                                    None
                                }
                            })
                        });

                    let is_newer = !latest.is_empty() && compare_semver(&latest, current) > 0;
                    let mut rt = shared.lock();
                    rt.updater.view.last_checked = Some(checked_at);
                    let skipped = rt.store.get::<String>(SKIPPED_KEY);
                    if is_newer && (manual || skipped.as_deref() != Some(latest.as_str())) {
                        rt.updater.view.status = "available".into();
                        rt.updater.view.version = Some(latest);
                        rt.updater.view.release_notes = notes;
                        rt.updater.view.show_prompt = true;
                        rt.updater.download_url = installer_url;
                    } else {
                        rt.updater.view.status = "not-available".into();
                        if manual {
                            rt.updater.view.show_prompt = true;
                            rt.updater.view.message = Some("You’re up to date.".into());
                        } else {
                            rt.updater.view.show_prompt = false;
                        }
                    }
                }
            }
            Err(err) => {
                log::error(&format!("Update check failed: {err}"));
                let mut rt = shared.lock();
                rt.updater.view.last_checked = Some(checked_at);
                if manual {
                    rt.updater.view.status = "error".into();
                    rt.updater.view.show_prompt = true;
                    rt.updater.view.error = Some("Couldn’t check for updates right now.".into());
                } else {
                    rt.updater.view.status = "idle".into();
                }
            }
        }
        push_state(&app, &shared);
    });
}

pub fn download_update(app: AppHandle, shared: SharedApp) {
    let (url, version) = {
        let mut rt = shared.lock();
        let Some(url) = rt.updater.download_url.clone() else {
            rt.updater.view.status = "error".into();
            rt.updater.view.error = Some("No installer found for this Windows architecture.".into());
            drop(rt);
            push_state(&app, &shared);
            return;
        };
        rt.updater.view.status = "downloading".into();
        rt.updater.view.percent = Some(0);
        rt.updater.view.error = None;
        (url, rt.updater.view.version.clone().unwrap_or_else(|| "latest".into()))
    };
    push_state(&app, &shared);

    std::thread::spawn(move || {
        let dest_dir = std::env::temp_dir().join("holocron-updates");
        let _ = fs::create_dir_all(&dest_dir);
        let dest = dest_dir.join(format!("Holocron-{version}-setup.exe"));

        let tls = ureq::tls::TlsConfig::builder()
            .provider(ureq::tls::TlsProvider::NativeTls)
            .build();
        let agent = ureq::Agent::config_builder()
            .tls_config(tls)
            .timeout_global(Some(Duration::from_secs(180)))
            .build()
            .new_agent();

        let res = (|| -> Result<(), String> {
            let resp = agent
                .get(&url)
                .header("User-Agent", format!("Holocron/{}", env!("CARGO_PKG_VERSION")))
                .call()
                .map_err(|e| e.to_string())?;
            let total = resp
                .headers()
                .get("content-length")
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.parse::<u64>().ok())
                .unwrap_or(0);
            let mut reader = resp.into_body().into_reader();
            let mut out = File::create(&dest).map_err(|e| e.to_string())?;
            let mut buf = [0u8; 65536];
            let mut written = 0u64;
            let mut last_pct = 0u8;
            loop {
                let n = reader.read(&mut buf).map_err(|e| e.to_string())?;
                if n == 0 {
                    break;
                }
                out.write_all(&buf[..n]).map_err(|e| e.to_string())?;
                written += n as u64;
                if total > 0 {
                    let pct = ((written * 100) / total).min(100) as u8;
                    if pct >= last_pct + 5 {
                        last_pct = pct;
                        shared.lock().updater.view.percent = Some(pct);
                        push_state(&app, &shared);
                    }
                }
            }
            Ok(())
        })();

        match res {
            Ok(()) => {
                let mut rt = shared.lock();
                rt.updater.view.status = "downloaded".into();
                rt.updater.view.percent = Some(100);
                rt.updater.view.show_prompt = true;
                rt.updater.downloaded_installer = Some(dest);
            }
            Err(err) => {
                log::error(&format!("Update download failed: {err}"));
                let mut rt = shared.lock();
                rt.updater.view.status = "error".into();
                rt.updater.view.error = Some(format!("Download failed: {err}"));
            }
        }
        push_state(&app, &shared);
    });
}

pub fn install_update(app: &AppHandle, shared: &SharedApp) {
    let installer = {
        let mut rt = shared.lock();
        rt.save_all();
        rt.updater.downloaded_installer.clone()
    };
    if let Some(exe) = installer {
        if exe.exists() {
            let _ = Command::new(&exe).arg("/S").spawn();
            app.exit(0);
        }
    }
}

pub fn skip_update(app: &AppHandle, shared: &SharedApp, version: &str) {
    {
        let mut rt = shared.lock();
        rt.store.set(SKIPPED_KEY, &version.to_string());
        rt.updater.view.show_prompt = false;
    }
    push_state(app, shared);
}

pub fn dismiss_update(app: &AppHandle, shared: &SharedApp) {
    shared.lock().updater.view.show_prompt = false;
    push_state(app, shared);
}

fn compare_semver(a: &str, b: &str) -> i32 {
    let parse = |s: &str| -> [u32; 3] {
        let mut parts = s.split('.').map(|p| p.parse::<u32>().unwrap_or(0));
        [
            parts.next().unwrap_or(0),
            parts.next().unwrap_or(0),
            parts.next().unwrap_or(0),
        ]
    };
    let pa = parse(a);
    let pb = parse(b);
    for i in 0..3 {
        if pa[i] != pb[i] {
            return if pa[i] > pb[i] { 1 } else { -1 };
        }
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_semver_versions() {
        assert!(compare_semver("0.2.0", "0.1.9") > 0);
        assert!(compare_semver("1.0.0", "0.99.0") > 0);
        assert_eq!(compare_semver("0.1.0", "0.1.0"), 0);
        assert!(compare_semver("0.1.0", "0.1.1") < 0);
    }
}
