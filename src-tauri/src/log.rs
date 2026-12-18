//! Persistent rotating log file in `%APPDATA%\Holocron\logs\holocron.log`.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;

use chrono::Local;

const MAX_LOG_BYTES: u64 = 2 * 1024 * 1024;

pub fn logs_folder() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("Holocron")
        .join("logs")
}

pub fn log_line(level: &str, message: &str) {
    let dir = logs_folder();
    let _ = fs::create_dir_all(&dir);
    let file_path = dir.join("holocron.log");

    if let Ok(meta) = fs::metadata(&file_path) {
        if meta.len() > MAX_LOG_BYTES {
            let backup = dir.join("holocron.log.1");
            let _ = fs::rename(&file_path, &backup);
        }
    }

    let ts = Local::now().format("%Y-%m-%d %H:%M:%S%.3f");
    let line = format!("[{ts}] [{level}] {message}\n");
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(&file_path) {
        let _ = f.write_all(line.as_bytes());
    }
}

pub fn info(message: &str) {
    eprintln!("[holocron-rust] {message}");
    log_line("INFO", message);
}

pub fn error(message: &str) {
    eprintln!("[holocron-rust ERROR] {message}");
    log_line("ERROR", message);
}
