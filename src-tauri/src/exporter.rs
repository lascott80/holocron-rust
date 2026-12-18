//! Export as HTML, Export as PDF (via Windows WebView2 `ICoreWebView2_7::PrintToPdf`),
//! and Print (`window.print()`).

use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use tauri::{AppHandle, WebviewUrl, WebviewWindowBuilder};
use tauri_plugin_dialog::DialogExt;
use uuid::Uuid;

pub fn sanitize_export_filename(title: &str, ext: &str) -> String {
    let clean: String = title
        .chars()
        .filter(|c| !matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') && !c.is_control())
        .collect::<String>()
        .trim_end_matches(['.', ' '])
        .trim()
        .to_string();
    let base = if clean.is_empty() { "Note" } else { &clean };
    format!("{base}.{ext}")
}

/// Exports rendered `html` as HTML, PDF, or sends to the system print dialog.
/// Returns `Ok(Some(saved_path))` for file exports, `Ok(None)` if cancelled or printed.
pub fn export_note(app: &AppHandle, format: &str, html: &str, title: &str) -> Result<Option<PathBuf>, String> {
    if format == "html" {
        let default_name = sanitize_export_filename(title, "html");
        let Some(chosen) = app
            .dialog()
            .file()
            .set_title("Export as HTML")
            .set_file_name(&default_name)
            .add_filter("Web page", &["html", "htm"])
            .blocking_save_file()
        else {
            return Ok(None);
        };
        let path = chosen.into_path().map_err(|e| e.to_string())?;
        fs::write(&path, html).map_err(|e| e.to_string())?;
        return Ok(Some(path));
    }

    if format == "pdf" {
        let default_name = sanitize_export_filename(title, "pdf");
        let Some(chosen) = app
            .dialog()
            .file()
            .set_title("Export as PDF")
            .set_file_name(&default_name)
            .add_filter("PDF document", &["pdf"])
            .blocking_save_file()
        else {
            return Ok(None);
        };
        let pdf_path = chosen.into_path().map_err(|e| e.to_string())?;
        print_html_to_pdf(app, html, &pdf_path)?;
        return Ok(Some(pdf_path));
    }

    if format == "print" {
        print_html_dialog(app, html)?;
        return Ok(None);
    }

    Err(format!("Unknown export format: {format}"))
}

fn print_html_to_pdf(app: &AppHandle, html: &str, pdf_path: &PathBuf) -> Result<(), String> {
    let tmp_html = std::env::temp_dir().join(format!("holocron-export-{}.html", Uuid::new_v4()));
    fs::write(&tmp_html, html).map_err(|e| e.to_string())?;

    let label = format!("export-{}", &Uuid::new_v4().to_string()[..8]);
    let file_url = format!(
        "file:///{}",
        tmp_html.to_string_lossy().replace('\\', "/")
    );
    let url = tauri::Url::parse(&file_url).map_err(|e| e.to_string())?;

    let win = WebviewWindowBuilder::new(app, &label, WebviewUrl::External(url))
        .title("Export")
        .visible(false)
        .inner_size(900.0, 1100.0)
        .build()
        .map_err(|e| e.to_string())?;

    // Give WebView2 a brief moment to finish laying out the static HTML document.
    std::thread::sleep(Duration::from_millis(350));

    #[cfg(windows)]
    let result = {
        use std::sync::mpsc;
        use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2_7;
        use webview2_com::PrintToPdfCompletedHandler;
        use windows_core::{Interface, HSTRING};

        let (tx, rx) = mpsc::channel::<Result<(), String>>();
        let out_str = pdf_path.to_string_lossy().to_string();

        win.with_webview(move |wv| {
            let core = unsafe { wv.controller().CoreWebView2() };
            match core.and_then(|c| c.cast::<ICoreWebView2_7>()) {
                Ok(wv7) => {
                    let tx_done = tx.clone();
                    let handler = PrintToPdfCompletedHandler::create(Box::new(move |err, ok| {
                        let _ = match err {
                            Ok(()) if ok => tx_done.send(Ok(())),
                            Ok(()) => tx_done.send(Err("WebView2 returned false for PrintToPdf".into())),
                            Err(e) => tx_done.send(Err(e.to_string())),
                        };
                        Ok(())
                    }));
                    let path_h = HSTRING::from(&out_str);
                    if let Err(e) = unsafe { wv7.PrintToPdf(&path_h, None, &handler) } {
                        let _ = tx.send(Err(e.to_string()));
                    }
                }
                Err(e) => {
                    let _ = tx.send(Err(e.to_string()));
                }
            }
        })
        .map_err(|e| e.to_string())?;

        rx.recv_timeout(Duration::from_secs(15))
            .map_err(|_| "PDF export timed out".to_string())?
    };

    #[cfg(not(windows))]
    let result: Result<(), String> = Err("PDF export via WebView2 is Windows-only".into());

    let _ = win.destroy();
    let _ = fs::remove_file(&tmp_html);
    result
}

fn print_html_dialog(app: &AppHandle, html: &str) -> Result<(), String> {
    let tmp_html = std::env::temp_dir().join(format!("holocron-print-{}.html", Uuid::new_v4()));
    let with_print = format!(
        "{html}<script>window.addEventListener('load', () => setTimeout(() => window.print(), 150));</script>"
    );
    fs::write(&tmp_html, with_print).map_err(|e| e.to_string())?;
    let label = format!("print-{}", &Uuid::new_v4().to_string()[..8]);
    let file_url = format!(
        "file:///{}",
        tmp_html.to_string_lossy().replace('\\', "/")
    );
    let url = tauri::Url::parse(&file_url).map_err(|e| e.to_string())?;
    let _ = WebviewWindowBuilder::new(app, &label, WebviewUrl::External(url))
        .title("Print — Holocron")
        .inner_size(860.0, 960.0)
        .center()
        .build()
        .map_err(|e| e.to_string())?;
    Ok(())
}
