//! Daily notes path formatting, calendar queries, and template placeholder rendering.

use chrono::{Datelike, Local, NaiveDate, Timelike};

pub const DEFAULT_DAILY_FORMAT: &str = "YYYY-MM-DD";

/// Formats a date using Moment/Obsidian-style tokens: YYYY, MMMM, MMM, MM, M, dddd, ddd, DD, D.
pub fn format_date(date: NaiveDate, format: &str) -> String {
    let fmt = if format.trim().is_empty() {
        DEFAULT_DAILY_FORMAT
    } else {
        format
    };
    let year = format!("{:04}", date.year());
    let month_full = date.format("%B").to_string();
    let month_short = date.format("%b").to_string();
    let month_pad = format!("{:02}", date.month());
    let month_num = date.month().to_string();
    let day_full = date.format("%A").to_string();
    let day_short = date.format("%a").to_string();
    let day_pad = format!("{:02}", date.day());
    let day_num = date.day().to_string();

    let mut out = String::with_capacity(fmt.len() + 8);
    let bytes = fmt.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let rest = &fmt[i..];
        if rest.starts_with("YYYY") {
            out.push_str(&year);
            i += 4;
        } else if rest.starts_with("MMMM") {
            out.push_str(&month_full);
            i += 4;
        } else if rest.starts_with("MMM") {
            out.push_str(&month_short);
            i += 3;
        } else if rest.starts_with("MM") {
            out.push_str(&month_pad);
            i += 2;
        } else if rest.starts_with("dddd") {
            out.push_str(&day_full);
            i += 4;
        } else if rest.starts_with("ddd") {
            out.push_str(&day_short);
            i += 3;
        } else if rest.starts_with("DD") {
            out.push_str(&day_pad);
            i += 2;
        } else if rest.starts_with('M') && !rest[1..].starts_with(|c: char| c.is_ascii_alphabetic()) {
            out.push_str(&month_num);
            i += 1;
        } else if rest.starts_with('D') && !rest[1..].starts_with(|c: char| c.is_ascii_alphabetic()) {
            out.push_str(&day_num);
            i += 1;
        } else {
            let ch = rest.chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

pub fn daily_note_path(date: NaiveDate, folder: &str, format: &str) -> String {
    let name = format_date(date, format);
    let clean_folder = folder.trim().trim_matches('/');
    if clean_folder.is_empty() {
        format!("{name}.md")
    } else {
        format!("{clean_folder}/{name}.md")
    }
}

/// Renders `{{date}}`, `{{date:FORMAT}}`, `{{time}}`, `{{title}}` placeholders in templates.
pub fn render_placeholders(template: &str, title: &str, date: NaiveDate, date_format: &str) -> String {
    let now = Local::now();
    let time_str = format!("{:02}:{:02}", now.hour(), now.minute());
    let default_date = format_date(date, date_format);

    let re = regex::Regex::new(r"\{\{\s*(date|time|title)(?::([^}]+))?\s*\}\}").unwrap();
    re.replace_all(template, |caps: &regex::Captures| {
        match &caps[1] {
            "title" => title.to_string(),
            "time" => time_str.clone(),
            "date" => match caps.get(2) {
                Some(custom) => format_date(date, custom.as_str().trim()),
                None => default_date.clone(),
            },
            _ => caps[0].to_string(),
        }
    })
    .into_owned()
}

/// Returns the 1-based day numbers in `(year, month_0_based)` that have an existing daily note.
pub fn daily_notes_in_month(
    all_notes: &[String],
    year: i32,
    month_zero_based: u32,
    folder: &str,
    format: &str,
) -> Vec<u32> {
    let month = month_zero_based + 1;
    let mut days = Vec::new();
    let note_set: std::collections::HashSet<String> = all_notes
        .iter()
        .map(|p| p.to_ascii_lowercase())
        .collect();
    for day in 1..=31 {
        if let Some(date) = NaiveDate::from_ymd_opt(year, month, day) {
            let candidate = daily_note_path(date, folder, format).to_ascii_lowercase();
            if note_set.contains(&candidate) {
                days.push(day);
            }
        }
    }
    days
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_daily_note_paths_and_templates() {
        let d = NaiveDate::from_ymd_opt(2026, 12, 18).unwrap();
        assert_eq!(daily_note_path(d, "Daily", "YYYY-MM-DD"), "Daily/2026-12-18.md");
        assert_eq!(daily_note_path(d, "Journal", "YYYY/MM/YYYY-MM-DD"), "Journal/2026/12/2026-12-18.md");
        let rendered = render_placeholders("# {{title}} — {{date}} ({{date:MMMM D}})", "Log", d, "YYYY-MM-DD");
        assert_eq!(rendered, "# Log — 2026-12-18 (December 18)");
    }
}
