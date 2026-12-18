//! 100% local text extraction for vault PDFs (`lopdf`) and screenshots/images
//! (Windows built-in `Windows.Media.Ocr.OcrEngine`). Never leaves the machine.

use std::path::Path;

const MAX_PDF_BYTES: u64 = 25 * 1024 * 1024;
const MAX_IMAGE_BYTES: u64 = 15 * 1024 * 1024;
const MAX_EXTRACTED_CHARS: usize = 200_000;

pub fn is_indexable_pdf(rel: &str) -> bool {
    rel.to_ascii_lowercase().ends_with(".pdf")
}

pub fn is_ocr_image(rel: &str) -> bool {
    let ext = rel.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "bmp" | "webp" | "tif" | "tiff")
}

/// Extracts searchable text from a PDF or image file locally, returning `None` if unsupported or empty.
pub fn extract_attachment_text(rel: &str, full_path: &Path) -> Option<String> {
    let meta = std::fs::metadata(full_path).ok()?;
    if is_indexable_pdf(rel) {
        if meta.len() == 0 || meta.len() > MAX_PDF_BYTES {
            return None;
        }
        return extract_pdf_text(full_path);
    }
    if is_ocr_image(rel) {
        if meta.len() == 0 || meta.len() > MAX_IMAGE_BYTES {
            return None;
        }
        return ocr_image_local(full_path);
    }
    None
}

fn extract_pdf_text(path: &Path) -> Option<String> {
    let doc = lopdf::Document::load(path).ok()?;
    let pages: Vec<u32> = doc.get_pages().keys().copied().collect();
    if pages.is_empty() {
        return None;
    }
    let raw = doc.extract_text(&pages).ok()?;
    normalize_extracted(&raw)
}

fn normalize_extracted(raw: &str) -> Option<String> {
    let cleaned: String = raw
        .lines()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    if cleaned.is_empty() {
        return None;
    }
    if cleaned.chars().count() > MAX_EXTRACTED_CHARS {
        Some(cleaned.chars().take(MAX_EXTRACTED_CHARS).collect())
    } else {
        Some(cleaned)
    }
}

/// Runs Windows 10/11 built-in WinRT OCR (`Windows.Media.Ocr.OcrEngine`) 100% locally.
fn ocr_image_local(path: &Path) -> Option<String> {
    #[cfg(windows)]
    {
        use windows::Graphics::Imaging::BitmapDecoder;
        use windows::Media::Ocr::OcrEngine;
        use windows::Storage::{FileAccessMode, StorageFile};
        use windows_core::HSTRING;

        let engine = OcrEngine::TryCreateFromUserProfileLanguages().ok()?;
        let abs = path.canonicalize().ok()?;
        // Strip \\?\ extended-length prefix if present so WinRT StorageFile accepts it.
        let clean_path = abs
            .to_string_lossy()
            .trim_start_matches(r"\\?\")
            .to_string();
        let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(&clean_path))
            .ok()?
            .join()
            .ok()?;
        let stream = file.OpenAsync(FileAccessMode::Read).ok()?.join().ok()?;
        let decoder = BitmapDecoder::CreateAsync(&stream).ok()?.join().ok()?;
        let bitmap = decoder.GetSoftwareBitmapAsync().ok()?.join().ok()?;
        let result = engine.RecognizeAsync(&bitmap).ok()?.join().ok()?;
        let lines = result.Lines().ok()?;
        let count = lines.Size().ok()?;
        let mut text_lines = Vec::with_capacity(count as usize);
        for i in 0..count {
            if let Ok(line) = lines.GetAt(i) {
                if let Ok(txt) = line.Text() {
                    let s = txt.to_string();
                    if !s.trim().is_empty() {
                        text_lines.push(s);
                    }
                }
            }
        }
        normalize_extracted(&text_lines.join("\n"))
    }

    #[cfg(not(windows))]
    {
        let _ = path;
        None
    }
}
